# lactose-net

Networking: the server end and the client end, the network thread and its staging queues,
the packer and the receiver, the reliable ordered channel, input queues, clock sync, and the
UDP, loopback and impaired transports (MILKMAN; log target `milkman`).

| | |
|---|---|
| Tier | backend |
| Determinism boundary | outside; no `#[system]`, no `impl StagedState`, nothing a world registers |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: all but `receive` and `client` is built, and of `client` what a session does with
input and the clock; the rest is facade.** Every signature is final. The other bodies of
`client` and those of `receive` are `todo!()` until `net-client` builds them ("Who builds
what"). A `NetworkThread` over a server's network half runs; one over a client's panics at its
first pump. Every sentence under
"Behaviour the signatures cannot express" is one a dependent crate may rely on and the
implementation must meet. Architecture sections 5.1, 9, 11 and 14 are the design, and
milestone 4's plan (decisions 5.1, 5.2, 5.7, 5.8 and 5.15) fixes what this file does not
reopen; where this file and the architecture disagree, the architecture wins and this file
is wrong. Decision D200 records the choices they left open. The wire's bytes are
`lactose_net_host::wire`'s text, the rules of interest and of the handles are
`crates/net-host/README.md`'s, and what a staged frame means is `crates/net-api/README.md`'s;
none of the three is restated here.

Amending a signature is allowed in the change that needs it. Say so in the change
description and list what changed. `tests/consumers.rs` holds nine compile-only sketches
of what each lane and caller below writes: a change that breaks one is a signature change
to list.

## Surface

| Module | Items | What it is |
|---|---|---|
| root | `Ended` | How a connection ended: the transport's reason, the peer's, or this end's |
| `server` | `server`, `ServerNetwork<T>`, `ServerSession`, `PackerTask`, `ServerEvent`, `ServerNetworkCounters`, `ServerBacklog` | The server end: a network half, a session half and the packer with its mailbox |
| `client` | `client`, `ClientConfig`, `ClientNetwork<T>`, `ClientSession`, `ClientEvent`, `ClientNetworkCounters`, `MAX_FRAMES_UNREAD` | The client end: a network half and a session half, with the interpolation buffer's reader |
| `thread` | `NetworkThread<H>`, `NetworkHalf` (sealed), `MAX_WAIT` | The dedicated thread that pumps one network half |
| `pack` | `Packer`, `PackerConfig`, `JoinBudget`, `PackerInput`, `PackerOutput`, `CutRequest`, `CutId`, `PackerCounters`, `SendCounters`, `Waits`, `WAIT_TICKS`, `CUT_RETRY_TICKS`, `RESYNC_SPACING_TICKS`, `MAX_FULL_FRAME_RECUTS` | The server's sender as a plain value |
| `receive` | `Receiver`, `Received`, `ReceiverCounters` | The client's receiver as a plain value |
| `channel` | `ChannelSender`, `ChannelReceiver`, `Direction`, `ChannelCounters` | The reliable ordered channel, one direction at a time |
| `input` | `InputSender`, `InputQueue`, `TakenInput` | The client's sender of samples and the server's queue for one connection |
| `clock` | `ClockEstimator`, `ClockConfig`, `ClockSample` | The client's clock estimator |
| `wire` | `WireSchema`, `WireForm`, `TransformForm`, `PhaseForm`; `StateDatagram`, `InputDatagram`, `Fragment`, `Receipt`, `ReceiptEntry`, `FullFrame`, `ServerMessage`, `ClientMessage`, `FromServer`, `FromClient`, `WireSpawn`, `WireRow`, `WireComponent`, `WireValue`; `parse_from_client`, `encode_input`, `encode_fragment`, `encode_receipt`, `encode_end`, `encode_relevance`; `Compressor`, `expand` | Every datagram and message as a value, with its encoder and its parser |
| `transport` | `UdpServer`, `UdpClient`, `UdpServerConfig`, `UdpCounters`, `UdpPacket`, `UdpRefusal`; `LoopbackServer`, `LoopbackDialer`, `LoopbackClient`, `LoopbackConfig`; `Impaired<T>`, `ImpairedConfig`, `Impairment`; `Wait` | The three transports |
| `random` | `Entropy`, `SystemEntropy`, `SeededEntropy`, `player_key` | The source of randomness, a parameter of both ends |

No iterator and no handle is returned as `impl Trait`. Hidden plumbing: none; the one
changeable item is the private trait behind `NetworkHalf`.

## Who builds what

| Lane | Builds |
|---|---|
| `net-transport` (built) | `transport`, `random`, `thread` |
| `net-wire` (built) | `wire`, `channel` |
| `net-pack` (built) | `pack`; `server::{server, PackerTask}`; `ServerNetwork::pump` but for inputs; `ServerSession` but for `inputs` |
| `net-client` | `receive`; `client::client`; `ClientNetwork::pump` but for inputs and the clock; `ClientSession` but for `input` and `clock` |
| `net-input` (built) | `input`, `clock`; `ServerSession::inputs` and the network half's hand-over of input datagrams; `ClientSession::{input, clock}` and the network half's sends of input and its observations, which `ClientNetwork::pump` calls (`src/client/steering.rs`) |

## What each consumer needs

| Consumer | Needs | Given by |
|---|---|---|
| `net-transport` | The suite run over each transport; the handshake's parser reached with no socket; a server that keeps and sends nothing before the cookie returns, read from counters; the thread over each half | `Link` implemented for the three, each dialling many clients and saying what it keeps of what is sent (`tests/transports.rs`); `UdpPacket::{parse, encode}` with `UdpRefusal`; `UdpCounters`; `NetworkThread::{spawn, stop}` |
| `net-wire` | Every type's round trip; two entries the mutation harness feeds; compression apart from parsing, so "refused before it is expanded" and "a server expands nothing" are testable; the channel with no transport and no round trip given, drained at one instant | `WireSchema::{encode_state, encode_message, parse_from_server, parse_message}`, `parse_from_client`, `Compressor`, `expand`; `ChannelSender::{next, receipt, round_trip, stalled}`, `ChannelReceiver` (sketch 2) |
| `net-pack` | The models of `crates/net-host/tests` ported over the real packer with no thread and no socket; an interest read by a proof; who holds a place and who waits for one, in order | `Packer::{handle, pack, interest, joining, waiting, counters}` |
| `net-client` | The receiver against a model packer's values; a buffer filled until the connection ends; the epoch a datagram must carry | `Receiver::{message, state, take, request_full, epoch, counters}`; `client` |
| `net-input` | A sample to the tick it names or substituted, never twice; row 97's measurements of the estimator with instants of the test's choosing | `InputSender`, `InputQueue`, `ClockEstimator` |
| `server-net` (`lactose-app`) | Connections with their keys; a seat taken; inputs by tick for `TickInput::inputs`; the gathered frame handed over; documents cut between runs at the tick the session stamps and gives back, shared by every client that asks at it, and handed over frames later; a client told why it ends; the join cap and the cap for one address; readiness for the hold; whether its packer keeps up | `ServerEvent`, `ServerSession::{admit, inputs, gathered, cut, document, refuse, end, backlog}`, `UdpServerConfig`, `PackerTask::run` (sketches 6 and 9) |
| `client-worlds` (`lactose-app`) | Frames for both inboxes in order, each `Relevant` with its stamp and each stamped failure in its frame; `JoinAccepted`; the clock at an instant; `ClientReady` and `ResyncRequest` sent; why a connection ended | `ClientEvent`, `ClientSession::{poll, clock, input, ready, resync, leave}` |
| `swarm` and the recorded `session` | Thirty-two client ends in one process with no thread of their own and nothing global; a link injected at the client's end; a run that is a function of its seeds | `client` over `Impaired<LoopbackClient>`, `ClientNetwork::pump(now)`, `SeededEntropy` |
| `client-bin`, `server-bin` | The network thread; the deployment's parameters; a reconnect after a drop and none after a seat was taken | `NetworkThread`, `PackerConfig`, `UdpServerConfig`, `Ended` |

`client-worlds` reads a `Relevant`'s stamp from `RegionRelevance::stamp` and a stamped
failure from `StagedFrame::failures`, and the packer reads who has claimed what from
`StagingFrame::claims` and the `NetId` bound to each predicted spawn from
`StagingFrame::binds` (`crates/net-api/README.md`, "The gather" and "The staged frame";
D200). The bodies here read and fill them.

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
- A recorded server keeps the same of its own background work, which this crate cannot
  see: it calls `PackerTask::run` at a fixed point of its frame, never from a job whose
  turn the scheduler chooses, and it hands each document over a fixed number of ticks
  after its cut, waiting for the work if it is not done. Which tick a document arrives
  at, and which frames the packer had taken when it packed, decide what each datagram
  carries, and the recorded run hashes every datagram.

### What the parts share

- A server end's three parts share one allocation that holds three mailboxes. A mailbox is
  a vector behind a mutex: a sender appends to it under the lock, and its one receiver
  takes the whole vector under the lock and reads it after releasing. No lock is held
  across a parse, a send, a pack or a call out of the crate, and no part holds two locks
  at once.

  | Mailbox | Appended by | Taken by | Holds |
  |---|---|---|---|
  | To the session | the network half; the packer task | `ServerSession::{poll, inputs}`, each taking all of it | connection events, parsed input datagrams; cut requests, readiness, resync notes |
  | To the packer | the network half; the session half | `PackerTask::run` | every `PackerInput` |
  | To the network half | the packer task; the session half | `ServerNetwork::pump` | finished datagrams, ends, the shutdown |

- One sender's entries are taken in the order it appended them. Two senders' entries are
  taken in the order their appends took the lock. The rules below depend on no order
  between two senders but these, which hold by construction: the network half appends a
  connection's `Connected` to the packer before it appends the event to the session, so
  an `Admit` follows its `Connected`; and a `Disconnected` is the last entry the network
  half appends for a connection, so the packer ignores what the session says of it later.
- The packer task appends to the session with no knowledge of what the network half has
  appended since it last ran, so a `Ready`, an `Unready`, a `Cut` or a `Resync` may lie
  behind the `Disconnected` of the connection it names. The session half drops it: it
  reports nothing of a connection it has reported ended, or has replaced in `admit`,
  whatever the packer appends later. It keeps the set of live connections for that.
- A seat's trade is decided by the session half alone, which knows both connections at
  the call: `admit` drops the old connection's queue and appends the `SeatTaken` end to
  the network half itself. The packer may take the `Admit` before or after the new
  connection's own `Disconnected`, ignores an `Admit` of a connection that is gone, and
  so ends nobody the session has not ended; the network half ignores a second end of one
  connection.
- An entry is freed by the part that took it, on that part's thread, after it has acted on
  it: a datagram's buffer is allocated by the packer task and freed by the network half
  after `send`; a gathered frame is allocated by the tick and freed by the packer task; a
  document's `Arc` is dropped by the packer when the last connection it was cut for has
  its message reported delivered, or ends, or when it is dropped as stale. The allocation
  of the mailboxes is freed by the last part dropped.
- Each mailbox also holds, under its lock, the count of entries waiting from each
  connection's datagrams, and whether its reader still reads. A part that was dropped and
  a network half that is closed read nothing more: an entry appended for either is freed
  at once, by the appender.
- `MAX_QUEUED_DATAGRAMS_PER_CONNECTION` counts each mailbox alone. An input datagram is
  one entry to the session, its samples, and one to the packer, its acknowledgement; a
  receipt and a message are one to the packer. A mailbox at its cap for a connection
  takes nothing more of that connection's: its next datagram for it is dropped and
  counted, and a message stays in its channel, unreported, until there is room ("The
  reliable channel"). It stops nothing in the other mailbox: a tick that stalls keeps no
  receipt from a packer that runs.
- What has no bound of its own, and why that is accepted. Gathered frames and documents
  wait for a packer that does not run, one frame a tick; finished datagrams wait for a
  network half that does not pump. Both are the server's own parts falling behind, which
  no peer causes, and to drop a gathered frame would cost every client a resync, so
  neither drops: `ServerSession::backlog` reports both, and `app` runs its packer at
  least once a send interval and logs a backlog that grows. Connections and their ends wait
  for the session and for the packer, two entries for each, and these a peer does cause. UDP
  bounds them for one address, which makes no more once `CLOSED_PER_ADDRESS_CAP` connections
  for each its cap allows have ended in the last two `COOKIE_SECONDS`, sixteen at the default,
  and for all of them only while at most 64 addresses do this, at the default: past that
  nothing bounds what waits but how fast the server reads connects ("The transports"). The
  loopback bounds none, whose dialler is the caller's own. What the packer reports waits for
  the session, and of that a peer causes a `ServerEvent::Resync` for each `ResyncRequest` the
  packer takes: a client that repeats them while the packer runs and no session polls added
  about 315 events a second, 56 bytes each. `app` starts the packer from the frame that polls,
  so the one does not run long without the other. A client's staged frames wait
  for a frame loop that does not poll (a window being dragged, a debugger); they are
  acknowledged before they are read, so the server does not slow down, and they have a
  bound: at one more than `MAX_FRAMES_UNREAD` the network half drops every frame that
  waits, counts them and, once the session polls again, asks for a resync, and the next
  frame read is a full frame.
- Nothing else is shared. The transport and every connection's channel receiver are the
  network half's alone; the mirror, every interest and every channel sender the packer's;
  every input queue the session half's.
- A client end's two parts share one allocation: a mailbox to the session (events, each
  frame an `Arc<StagedFrame>` nobody changes after it is built), a mailbox to the network
  half (samples, `ClientReady`, `ResyncRequest`, the leave, and that a snap was given, which
  the samples after it are to be judged by), and one slot that holds a clone of the clock
  estimator, overwritten by the network half after each observation and each change of the
  time scale and cloned by `ClientSession::clock`. All three are behind mutexes, held as above. The
  interpolation buffer is `lactose-net-host`'s: its writer is the network half's and its
  reader is given to the caller.
- A `NetworkThread` shares with its thread a flag (an `AtomicBool` stored `Release` by
  `stop` and by drop, the drop at the end of `stop` among them, never cleared, and loaded
  with `Acquire` before every pump) and a slot (a mutex over three states: the thread has the
  half, the half waits, nobody will take it). The thread's last act is to put the half into
  the slot, or to drop it if the handle was dropped before. `stop` joins the thread and then
  takes the slot. Nothing parks: the thread learns of the flag, and of what was
  handed to its half, at its next pump.
- **Closed** means one thing on every half. A network half is `closed` when its end is
  over: after `shutdown`, after the session half or the packer task was dropped and the
  pass after it ended every connection with `EndReason::Left`, and on a client when its
  connection ended. A session half's `closed()` is true when the network half is closed
  or was dropped (on a server, also when the packer was dropped): a closed half that sits
  in its thread's slot counts as one that was dropped. The events appended before that
  are read by one more `poll`, the reason a client's connection ended among them, and
  nothing is reported after it. What a session half hands over once it is closed is
  freed at once.
- A network half that is dropped sends nothing more. Its peers hear what its last pump
  sent, and after that what its transport does when dropped: a loopback's peer reads
  `Remote`, a UDP peer hears nothing and reads `TimedOut`. An owner that wants its peers
  told why calls `leave` or `shutdown` and then `stop`, or pumps the half until it is
  `closed`.

### The network thread

- `NetworkThread::spawn` starts one thread through `Platform::spawn_thread` at
  `ThreadClass::Network`. Its loop is: load the flag; read the clock; `pump(now)`; end if
  the flag was set when it was loaded or the half is closed; else `Wait::wait` for the
  lesser of `MAX_WAIT` and the time to the instant the pump returned. Nothing else runs
  on it.
- The flag is loaded before the pump and acted on after it. What another thread handed
  the half before it called `stop`, or before it dropped the thread's handle, was
  appended before the flag was stored, so a pump that begins after the flag is set takes
  it: `leave` then `stop`, and `shutdown` then drop, send their reasons. `stop` returns
  within the wait in progress and two pumps.
- One pump polls its transport once, and a transport reads at most
  `MAX_DATAGRAMS_PER_POLL` datagrams a poll, whatever they hold. A flood cannot hold a
  pump open: what the other parts handed over still leaves, `stop` still returns, and the
  rest of the socket is read by the next pump, before which `wait` returns at once.
- A datagram is parsed at the first pump after it arrives, and what another part handed
  the half leaves at the first pump after it was appended. How long that is, is the wait
  in progress and a pump. `MAX_WAIT`, 1 ms, is what the thread asks of `Wait::wait`, not
  what a platform keeps ("What a wait costs").
- Dropping the handle does not wait: the thread ends as for `stop` and drops the half as
  its last act. A half whose thread had already ended is dropped with the handle.
- A network half needs no thread: its owner calls `pump(now)` as often as it wants
  datagrams parsed and sent, from whichever thread owns the half at that time. The
  instant `pump` returns is after `now` and leaves out the transport's own timers (a
  dial's resend, a timeout, what an impaired link holds), which `Transport` has no call
  for; such an owner pumps at least every `MAX_WAIT` of its own instants, as the thread
  does, or an injected delay reads longer than it was drawn.

### What a wait costs

The standard library waits on a socket only by a blocking read with a receive timeout, which
a datagram ends early; a sleep ends when it ends. The UDP transports use, on each platform,
the one that keeps closer to the millisecond asked (`src/transport/socket.rs`).

| Platform | `wait` | A datagram wakes it | Why |
|---|---|---|---|
| macOS | in the socket | yes | Measured, below: a receive timeout is as short as a sleep at the median and closer at the 99th percentile. |
| Linux | sleeps | no | Measured, below: a sleep is the closer. The kernel keeps `SO_RCVTIMEO` in ticks of its clock (`sock_set_timeout`, `net/core/sock.c`), and a tick is 1 to 10 ms, 4 ms by default (`time(7)`); a sleep is `clock_nanosleep` on a high-resolution timer, which `time(7)` says the tick does not bound. |
| Windows | sleeps | no | Measured, below: a sleep is the closer. `SO_RCVTIMEO` is whole milliseconds (Microsoft's "SOL_SOCKET Socket Options"), and before Windows 8 and Windows Server 2019 a receive waited half a second longer than asked (GNAT User's Guide, "Windows Socket Timeouts"); the standard library's `sleep` uses a high-resolution waitable timer (`library/std/src/sys/thread/windows.rs`), and `Sleep`, on the clock's tick of up to 15.6 ms, where the system has none. |

A wait of 1 ms on macOS 27.2.1, an M1, 25 December 2026, in the test profile:

| Ten runs of 500 waits, load averages 3.87 14.68 20.76 before and 3.34 13.86 20.32 after | Median, by run | 99th percentile, by run | Longest of all |
|---|---|---|---|
| In the socket, and again as the transport waits: twenty runs | 1.08 to 1.14 ms | 1.26 to 1.27 ms | 1.29 ms |
| Asleep | 1.08 to 1.09 ms | 1.51 to 1.52 ms | 1.53 ms |

In one run beside other builds, at load averages of 18.54 27.67 26.17 after it, the two
waits in the socket were 1.28 ms at the median, 1.36 and 1.83 ms at the 99th percentile and
14.6 and 6.8 ms at the longest, and the sleep 1.52 ms, 1.61 ms and 2.5 ms. What an idle
thread costs was not measured again: the probe of D200's fix round counted 786 wakes a
second for 1.25% of one core on the same M1.

On Linux and Windows the figures are those of CI's hosted machines, two runs of the test on
25 December 2026, whose load is not known: they choose between two waits and are no record, and
what a player's own machine keeps is not read.

| Two runs, a wait of 1 ms | Median | 99th percentile | Longest |
|---|---|---|---|
| Linux (Ubuntu 26.04, 500 waits), in the socket | 2.01 and 2.00 ms | 3.54 and 3.66 ms | 4.35 ms |
| Linux, asleep | 1.06 and 1.06 ms | 2.03 and 2.07 ms | 3.71 ms |
| Windows (Server 2025, 50 waits), in the socket | 27.3 and 26.4 ms | 43.5 and 34.8 ms | 43.5 ms |
| Windows, asleep | 1.54 and 1.12 ms | 1.99 and 1.66 ms | 1.99 ms |

With 50 waits the 99th percentile is the longest. The unit test `a_wait_of_a_millisecond_is_one`
prints the figures of whatever machine runs it, in CI's log too (`.config/nextest.toml` has its
output shown when it passes), and fails only if the wait in use is under half a millisecond or
over a hundred at its median.

### What waits in a socket

What arrives between two polls waits in the socket's receive buffer, whose size the standard
library cannot set, and what arrives while that is full is lost without a word. The buffer is
the system's default, and a system charges it more for a datagram than the datagram's bytes:

| Platform | Default | Full datagrams (1,209 bytes) | Datagrams of a few bytes | From |
|---|---|---|---|---|
| macOS | 786,896 bytes | 634 | 4,099 | Measured on macOS 27.2.1, 25 December 2026, on the loopback address |
| Linux | 212,992 bytes | about 93 | about 220 | Not measured. The kernel's sources: `SK_RMEM_DEFAULT`, against the memory a datagram occupies (`__udp_enqueue_schedule_skb`), 896 to 960 bytes for the smallest on kernels 6.8 to 7.0. A network card's driver may take more for each |
| Windows | 64 KiB | at most 54 | not known | Not measured. Arithmetic over the datagrams' bytes alone |

So for whoever sends, which is the packer and each network half (`ChannelSender::next` bounds
no burst: who drains it does): **at most 32 full datagrams leave for one peer in one pump**, a
state datagram, the fragments of a message and a close's repeats together, and the rest at
later pumps, `MAX_WAIT` apart. That is a third of what Linux's buffer holds and three fifths
of what Windows' may; of a burst past about 93 on Linux, or 54 on Windows, the
last are lost to a peer that does not read meanwhile, and a channel sends them again a round
trip and a half later. The rate is the packer's, which made each datagram at its time, and a
network half applies none: one that stood still for two seconds while the packer ran then sent
a peer 28, 28, 28, 28 and 8 datagrams a millisecond apart, 120 in all, which passes both
figures. A server's clients share its one socket: 32 clients that each send one
datagram a tick fill Linux's buffer in seven ticks of a network thread that does not run. A
test that needs datagrams to wait unread sends fewer than these.

### The transports

- Each passes `lactose_net_host::conformance::run` under what its link says it keeps of
  what is sent, and keeps `Transport`'s contract, of which `poll(now)` is the only source
  of time. The loopback's link answers `Ordered`; UDP on the machine's loopback address
  answers `Unordered`, so the transport that ships is held to every arrival; `Impaired`
  with no loss answers `Unordered`, since its jitter reorders, and with loss `Lossy`.
- Every transport hands a connection's close over behind every datagram sent on it
  before the close, from either end, as far as the network keeps their order. A
  transport that reads a socket bounds what one `poll` reads; the loopback and
  `Impaired` yield what is due.
- **UDP.** The datagrams, the handshake, the cookie, the token and every cap are
  `lactose_net_host::wire`'s ("The engine's own transport"). A server keeps nothing for an
  address before a connect returns its cookie and until then sends that address nothing
  larger than the datagram it answers, and to at most `MAX_HELLOS_PER_POLL` hellos a poll:
  the rest are dropped and counted (`hellos_over`), and a client says hello again. A connect
  is checked in the order that text gives,
  and the first check that fails decides: the cookie; the credential's length; whether it
  repeats a connect already answered; the handshake; the caps. A repeat of a live
  connection's connect is answered with the same accept whatever the caps say by then, and a
  repeat of one that ended in the last two `COOKIE_SECONDS` is dropped, so a connect the
  link duplicated makes no connection nobody holds. Another handshake is refused `Mismatch`,
  a connect over `connections` `Full`, over `per_address` `AddressFull`. The caps count
  keys: two live connections of one key count as one, and a third is refused `Full`. So the
  player whose link dropped takes the seat back on a full server, where the dead connection
  stands until its timeout (decision 5.8), unless its address has spent what it may end, which
  the next sentences say; an address that dials twice with each of its keys takes nobody's
  place by it; and a server holds at most twice its cap of connections. A connect those caps
  let pass is refused `AddressFull` all the same, whatever its key, while the server remembers
  `CLOSED_PER_ADDRESS_CAP` times `per_address` ended connections of its address, sixteen at
  the default, each for two `COOKIE_SECONDS`. Those sixteen are the address's together and no
  player's own: a neighbour that connects and leaves can spend them, and a player of that
  address whose link dropped is then refused, the trade of its own seat with it, until enough
  of them expire; a neighbour that goes on, and is quicker to each, keeps it out for as long.
  The bound holds while at most `MAX_CLOSED_REMEMBERED` over `CLOSED_PER_ADDRESS_CAP` times
  `per_address` addresses do this, 1024 / (4 * 4) = 64 at the default, since the server
  remembers `MAX_CLOSED_REMEMBERED` ended connections of all addresses together and forgets
  the oldest. When more of them take turns, each address's are forgotten before they count,
  none is refused for them, and what the cap keeps out is back: connections made and ended as
  fast as the server reads connects, two entries for the session and two for the packer each,
  and a connect repeated for a forgotten one, which makes a connection nobody holds. So many
  addresses need not be many hosts: a home line may hold 256 of IPv6, a /64 each. The server
  does not refuse connects while its list is full, since whoever kept it full would then keep
  every other address out. A host whose players share an address raises `per_address`, which
  raises both caps and lowers the count of addresses; a swarm on 127.0.0.1 gives it as many as
  it has clients. A server that has given every connection ID, 2^32 - 1 of them, refuses each
  connect `Full` until it is started again; at the default, one address would take decades to
  use them up, and more addresses than the bound holds for could do it in days. An address is
  an IPv4 address whole or the first 64 bits of an IPv6 one, and the port is no part of it. An
  IPv4 address mapped into an IPv6 one (`::ffff:0:0/96`) is that IPv4 address, since a socket
  that serves both families reports every IPv4 peer so, and by 64 bits they would all be one
  address; no other IPv6 address that holds an IPv4 one is told apart from its neighbours. A
  connect whose token cannot be drawn because `Entropy::fill` failed, or whose token the same
  peer holds already, is dropped unanswered and counted (`without_entropy`). `player_key`
  answers the credential of the connect. A dial resends its current step every 250 ms of the
  instants given and gives up, `TimedOut`, at `CONNECTION_TIMEOUT` from its first `poll`,
  whatever step it reached; it drops and counts a cookie, an accept or a refuse that is not
  its dial's. `UdpPacket::parse` is the only parser of what a socket yields: a refuse for a
  mismatch parses to the server's whole handshake (`UdpRefusal`), and the client makes the
  trait's `Refusal` of it with
  `Handshake::check`. One `poll` reads at most `MAX_DATAGRAMS_PER_POLL` datagrams and yields
  their events in the socket's order; `poll` and `send` never block, and `wait` is the one
  call that may. One server `poll` yields the connections its owner closed since the last
  first, and those that timed out last, by ascending ID. A connection is silent from the
  poll that read its last datagram with its token; a repeated connect is none, and nor is a
  datagram that still waits in the socket behind a poll's bound: under a flood a peer unheard
  for the whole of `CONNECTION_TIMEOUT` is timed out though its next datagram has arrived,
  where a grace would let the flood keep every dead connection. A datagram the system has no
  room to send is dropped as a link drops one, and `send` answers `Ok`. A socket the
  system has broken reads as silence: nothing here yields `Failed`. Dropping an end tells
  its peer nothing.
- **Which address a server is bound to** is `server-bin`'s to choose. One bound to `[::]`
  serves IPv6 alone on Windows, and IPv4 beside it on macOS and by Linux's default. One bound
  to an unspecified address on a host of several may answer from another of them than the
  client dialled, and the client drops the answer as a stray. So a host names the address its
  clients dial, and runs an end on each if there are more than one.
- **Loopback.** No socket and no handshake's datagrams. A dial is accepted or refused at the
  server's next `poll`: refused `Mismatch` for another handshake and `Full` over
  `connections`, which counts keys as UDP's does. Every datagram arrives once, whole, in the
  order sent, at the first `poll` of the receiving end after its `send`, and a close behind
  them. One server `poll` has one order: the connections its owner closed since the last, in
  the order closed; the connections in ascending ID, each one's datagrams and then its close;
  then the dials since the last, in the order made, each given the next connection ID and
  followed by its close if its client was dropped since. So a client that leaves a full
  server leaves its seat to the next dial, as over UDP. It has no timeout: a connection ends
  when an end calls `disconnect` or is dropped, which the other end reports `Remote`, and a
  dial still waiting when the server's end is dropped ends `Failed`. Each end is `Send`, and
  the two directions of a connection are queues behind one mutex each.
- **Impaired.** Wraps either end of either transport. What it does to a datagram is drawn
  from its seed in the order of the calls made on it; see its type's text. A close
  follows the datagrams it holds for the connection, both ways: a `Disconnected` from the
  transport below is yielded after the datagrams that transport yielded before it, and a
  `disconnect` hands the transport below the sends still held, at the call, and then the
  close. An end is closed in the pass that sends its reason and polls its transport no
  more, so a close that waited for a later `poll` would never leave, and the reason with
  it. So the reason an end sends as its last datagrams crosses the link under the link's
  loss, without what was left of its delay.
  Around a server's end it passes a `Connected` at once and holds an end back, so its caller
  may have more connections at a time than twice the inner server's cap. Its type's text has
  the order of one `poll` among connections.
  Its `stats` answer no round trip. It is the only place a recorded test's loss and delay
  come from (decision 5.1).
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
- A value is checked by one set of functions on both sides, so what a parser returns needs
  no second look for what `lactose_net_host::wire` calls a parse error: a component's bytes
  are a value of its type, a spawn's transform is exact if its flag says claimed and
  quantised if it does not, a statement's keys are transient components that are not
  replicated, every list is in its order. What only a mirror knows (that a handle is held,
  that a spawn's is free, that a row's transform is in the form its entity's claim asks for)
  is the receiver's to check.
- `WireSchema::state_len` and `encode_state` each walk and check the whole datagram. A packer
  that fills one entry by entry sums what its entries take, by the text's forms, and calls
  neither per entry.
- `WireSchema` is the only thing a parser of a server's datagrams needs beside the bytes:
  the registry's replicated components with their lengths, and the form. Both ends build
  it from the same registration and put `WireSchema::protocol` in their handshake, so two
  builds that disagree on a length, a key or the form refuse each other before a datagram
  above the transport is parsed.
- Only a server compresses and only a client expands: a server that is sent a frame parses
  it as the message it is not, and expands nothing. A `Compressor` is one zstd context, kept
  from message to message; it gives the same bytes on every target for the same message,
  whatever it compressed before. `expand` believes nothing: a frame that states no size, or
  more than `MAX_EXPANDED_MESSAGE_BYTES`, is refused before it is given a byte of room, and
  any other is expanded into exactly the room it states, where one that lied ends.
- The packer owns the one `Compressor` of a server, so messages are compressed on the thread
  that calls `PackerTask::run`, a background job of the server and never its tick: a
  server's tick is held to 16 ms, a joining player's among the others, and builds no
  message. A message of 230,000 bytes costs that thread 0.09 ms to compress, and the full
  frame of `walkers`, 529,139 bytes of sixteen regions and 274 entities with every value
  exact, 0.25 ms after 0.10 ms to encode it; it leaves as 27,242 bytes, 23 fragments. The
  client expands it in 0.07 ms and parses it in 0.27 ms. A state datagram of 1,155 bytes and
  17 rows parses in 0.8 µs. Medians over the state at tick 600, release, on the Apple M1 at
  a load average of 3.9, each a loop over one warm input; steering and no gate. The 99th
  percentiles are at most a quarter above, and the first of a cold context was not read.
- A quantised position is relative to the origin of the region the receiver's mirror has
  the entity in once the datagram's own spawns and moves are counted, from
  `WireForm::origins`; a row carries no region, and a region the map lacks has the origin
  zero. The origins are cooked data and are covered by the handshake's `CookedDataHash`.
- A spawn names its entity twice: by the `NetId` the server bound to it, which every
  entity has, and, for an entity that came from a predicted spawn, by that origin, to
  every client and not to its player alone. `WireSpawn::key` is the key the entity's
  rows, moves and tombstones are staged under. A state datagram and a full frame carry
  the epoch of the handles they name.
- A receipt states each message its receiver holds part of, the one `next` names
  included, by that message's fragment count and a bitmap of that length
  (`ReceiptEntry`); the largest a receiver within its caps can owe is at most
  `RECEIPT_BYTES_MAX`.

### The reliable channel

- `lactose_net_host::wire`, "The reliable ordered channel", is the contract. In this
  crate's terms: a message is *handed on* when `ChannelReceiver::take` returns it, and
  *reported delivered* when `ChannelSender::receipt` appends its sequence.
- A sender's resend clock is its own. `ChannelSender` measures its round trip from the
  instants `next` and `receipt` are given, from each fragment's first write, starting at
  `INITIAL_ROUND_TRIP_MILLIS` and never more than `MAX_ROUND_TRIP_MILLIS`. A fragment written
  again is measured from its first write, which reads long and, under the cap, never short: a
  link whose round trip passes the resend delay is learnt from its first receipts, where a
  measure of the fragments written once alone would never learn it and would send everything
  twice; and a fragment the link lost is measured at least a resend delay too long, so under
  loss the estimate stands above the link's round trip, by no more than the cap allows. A
  round trip above the cap reads short: up to a second and a half the delay still covers it,
  and above that each fragment is written twice or more, once more for each resend delay in
  the round trip, for as long as the link stays so. It writes a fragment again only when a
  round trip and a half and one `RECEIPT_INTERVAL_MILLIS` have passed with no receipt
  covering it: never at the instant it wrote it, so a caller that
  drains `next` at one instant ends, and never before the receipt that would have covered it
  could arrive. Nobody gives a sender a transport's estimate, which a loopback reports as zero
  and an impaired link does not report. The packer gives a connection's sender the instant
  each receipt arrived (`PackerInput::Receipt::at`, read by the network half's pass).
- A receipt is owed after a fragment, a duplicate too, and after a message is handed on
  (`ChannelReceiver::owes_receipt`). A half that left a message untaken for want of room, and
  takes it later, owes the receipt that says so though no fragment came since; one that
  takes first and sends its receipt after, in one pass, sends one for both.
- A message covered whole that no receipt passes is asked after: its last fragment goes
  again once `IDLE_RECEIPT_MILLIS` and the resend delay have passed, and counts as `resent`.
  It is what mends a connection whose last receipt was lost.
- `ChannelSender::due(now)` names the instant `next` will first write at, and so how long an
  owner with nothing else to do may wait.
- A network half sends the receipt it owes at its first pass at least
  `RECEIPT_INTERVAL_MILLIS` after the last it sent, and one when it has sent its peer no
  datagram for `IDLE_RECEIPT_MILLIS`.
- A network half parses a message it took, and keeps what the message holds (the client's
  receiver has it pending; the server's half has appended it to the packer's mailbox),
  before it sends a receipt whose `next` is past it. So a server that reads a message
  reported delivered knows that the client's receiver holds it and every message before
  it.
- A server's network half takes a message from a connection's receiver only while that
  connection has fewer than `MAX_QUEUED_DATAGRAMS_PER_CONNECTION` entries waiting in the
  packer's mailbox; a message that is not taken is not reported and is lost by nobody.
- A channel that stands still ends its connection with `Protocol`, from either side: a
  receiver that holds part of a message, or a message behind one it holds nothing of, and
  is sent no fragment it lacked for `PARTIAL_MESSAGE_SECONDS`
  (`ChannelReceiver::expired`), and a sender with a message begun that no receipt advances for `UNREPORTED_STALL_SECONDS`
  (`ChannelSender::stalled`). Neither limits how long a message may take: the largest
  takes about seventeen seconds at sixty fragments a second and ends nothing.

### Input

- A client's sample for a tick is given once to `ClientSession::input`, and is the value
  its prediction world simulates, for every tick it steps. The network half sends
  `packets_per_second` input datagrams for each sixty samples, each at the first pump after
  the sample that earned it, and each carries the newest samples held, at most
  `REDUNDANT_SAMPLES`. They are counted by the samples and not by a clock: turns counted in
  seconds drift against the ticks, which the server's clock paces, and leave a sample waiting
  each time one falls behind a frame. A frame that stepped several ticks sends one datagram at
  once and what it owes besides, three at the most, an interval apart, unless newer samples
  take them. The frame after one that woke late often steps no tick, and a loss would leave
  the late one's ticks to the frame after that.
- A client whose clock is set back gives ticks again, and they are sent again: `InputSender`
  goes on from the tick it is given and forgets the samples after it. The server keeps the
  first sample it was delivered for a tick, so one that reached it before is not replaced, and
  one that is sent again to a tick already taken is dropped.
- `ServerSession::inputs(tick, ..)` gives each admitted connection's player the entry
  `InputQueue::take(tick)` yields. A sample reaches the tick it names or is substituted,
  and no sample is applied twice. Until a connection's first received sample has been
  given, a tick with no sample inserts nothing, the player's row reads idle
  (`crates/input/README.md`) and nothing is reported substituted; but a connection whose
  samples all come too late is told so: from the oldest tick of the first datagram that
  arrived on, a tick with no sample is a substitute, idle until there is a sample to hold. Its
  estimator would otherwise read a margin of nothing for ever. A connection's queue
  starts empty when it is admitted, also when it takes a held seat: nothing of the old
  connection's samples is applied for the new one.
- Samples of a connection that is not admitted are dropped.
- The client is told of a substituted tick in the state datagrams' `substituted` field, by
  a bit counted back from the datagram's tick: in every state datagram whose tick is at or
  after it and less than `SUBSTITUTED_WINDOW_TICKS` after it, until one that named it is
  acknowledged, and in none later. The packer knows a tick from `PackerInput::Applied`,
  which reaches it before the gather of that tick, and names every tick it owes in every
  datagram, whatever the budget: the field is four bytes of `STATE_FIXED_BYTES_MAX`. A
  tick 32 ticks old is dropped and never named, since a prediction ring could not take it
  and would answer with a resync. No datagram of those ticks was acknowledged, so the
  client staged one that named it, and was told, or staged none in that time. Nothing is
  rolled back for a tick never told, and the rows the client is sent correct what a row
  states. A claim, or a region an entity was moved to, that the prediction world made
  from its own sample of that tick is stated by no row and stands
  (`crates/net-api/README.md`, "The staged frame"). The packer asks for no full frame for
  a tick it drops: it cannot tell a client that was never told from one whose
  acknowledgement did not return.
- A sample counts as lost when its tick is taken and the queue holds none for it. The
  jitter window is the client's: `ClockConfig::target_margin` ticks, which the estimator
  holds the server's reported margin to.
- The margin of a tick is the newest tick of the newest datagram received, by sequence, less
  that tick, saturating: not the highest tick ever received, which a client that set its clock
  back would be told of until its ticks reached it again, and which one forged tick would hold.
- A queue takes samples for the `SampleHistory::CAPACITY` ticks, eight, from the next one on.
  A datagram that reaches further waits whole in the queue and is offered again at each tick
  taken, so a server that stood still, and finds in one mailbox what its client sent in time
  over many ticks, gives each of the ticks it owes its sample.
- What one client can do to a queue is bounded, and a queue is written by its own connection
  alone. The mailbox before it holds `MAX_QUEUED_DATAGRAMS_PER_CONNECTION` of a connection's
  datagrams, sixty-four, and as many wait in the queue: a little over a second at sixty a
  second. What comes when either is full is dropped, so a longer stand costs the ticks past
  that. Ticks are compared by their wrapping difference. A forged tick, however far ahead,
  moves nothing and holds one of the sixty-four places until the next datagram of a newer
  sequence that ends before it, which is any honest one: a client whose clock went back samples
  those ticks again, so what waits past its newest datagram is dropped. A connection that
  forges for good keeps sixty-four datagrams of its own, and each tick offers their 512
  samples again.
- `inputs` empties the session's mailbox: the events it finds are reported by the next `poll`,
  in their order. A tick not after the last one asked for is refused, and moves nothing.
- An input datagram is 175 bytes at the most: a kind, a header of 13 with its acknowledgement,
  a count, and eight samples of 20, which the wire does not code against one another. At sixty
  a second that is 10.5 kB a second.

### The clock

- Every state datagram that parses is observed by the estimator, staged or not: its tick, its
  margin, and the round trip its header measures, which is the time since the input datagram
  it acknowledges was sent less `held`. So a client whose resync request waits out its
  spacing, or waits for a place, keeps its clock: it is sent state datagrams until its
  frame's cut is asked for and from the cut. Two waits are silent. A client admitted hears
  none until its first frame's cut, so its estimator's first observation is of the cut's tick
  or later, and it has the frame's flight to settle in before the frame is staged. After a
  full gathered frame every connection hears none until its own frame's cut, which comes in
  the order of places: the estimate coasts for that long, and the idle receipt keeps the
  connection. With sixteen honest clients that is two to six seconds, and about twenty-two
  more for each four places that clients which dribble hold; it ends no connection. No bound
  is set on it. The bound would be a cut without a place for a connection that has wanted a
  frame for `RESYNC_SPACING_TICKS`, and what would bring it is a wait over five seconds
  measured with honest clients in `server-16`, or milestone 5's overload ladder.
- `held` is counted to the `now` the packer was given. `PackerTask::run(now)` reads no
  clock: its caller reads `now` immediately before the call, on the thread that makes it.
  A round trip then reads long by one `pack` and by the datagram's wait for the network
  half's next pump. A caller that passes an older instant, a frame's `now` to a job that
  ran later, adds the difference to every client's round trip and half of it to its lead.
  An input datagram that arrived after that `now` has a `held` of zero. The same holds
  for a channel's sender, which is given a receipt's arrival and the `now` of `pack`: an
  instant before the latest it was given counts as that one.
- `ClientSession::clock(now)` evaluates the estimator's state as of the network half's last
  pass at the caller's `now`, so the estimate does not age in a mailbox. It answers the
  estimate and the received time in one `ClockReading`, both of one clone: read one after the
  other they could lie either side of an observation. The frame that paces the prediction
  world calls it, once and before it steps the world, and hands what else needs the clock what
  it read. A frame that steps first moves its clock a frame late and lands short by that frame:
  at twenty-five or thirty frames a second a client that joins over a long link may then be
  told to snap up to eight times before it settles, where the other order is told twice at the
  most.
- `ClockReading::received` is the server time of the state a datagram arriving at `now` would
  carry: `now` in ticks less the mean transit of the datagrams observed in tick order, over
  the last 64 ticks of them. It anchors `server_tick`, which is it and half `round_trip()`,
  and a frame samples the interpolation buffer behind it (D204). An observation moves it by a
  quarter of a tick at the most, and back by no more than a quarter of the time since the one
  before it as well, so that datagrams which waited together do not turn it back. It steps
  where every transit for sixteen ticks was more than `snap_ticks`, four, from the mean: the
  way back got longer or shorter, or the server stood still or its ticks jumped. **A step is
  no `snap`:** the client's own clock is right through it, no input is lost by it, and a frame
  that samples by the received time is ready for a step at any frame, either way. A datagram
  not after the newest observed tells nothing, its margin and its round trip included.
- Nothing says that the received time stepped, but a frame can tell it by its size. From one
  frame to the next the received time goes the frame's own time at the replicated scale, within
  about a tick; where it goes another way by more than `snap_ticks`, it stepped. It steps back
  where the way back got longer, by 4.2 ticks for six more and 12.5 for fifteen, so whatever is
  drawn by it jumps back; and on where it got shorter, by 4.0 ticks for five fewer and 13.2 for
  fifteen, so that skips. A server that stood still steps it back by what it owed, and on again
  as it catches up: by up to 54 ticks after three seconds at 2 ms for each tick owed, and by
  more where a tick takes longer. A change just past the limit steps it by the limit or not at
  all.
- `lead_ticks` is from `server_tick` to the server's tick when an input datagram that leaves
  now arrives there, and a jitter margin. The first part is measured by each datagram that
  measures a round trip, as that and how far its tick is ahead of the received time: what the
  way back did to the datagram is in both and cancels. So a datagram that waited for a client
  that stood still tells the truth, and so does the first after a change of either delay.
- The clock snaps at a margin more than `snap_ticks` from the one aimed at, and at nothing
  else: late by that for eight of the server's ticks, or early by it for sixteen of the
  client's. A burst of losses ends sooner, and so does a server that runs the ticks it owes.
  The estimate says `snap` once for each that was decided. That answer, and not a jump in the
  ticks of the samples, is what begins the client's clock anew: the session half tells the
  network half (`Steering::moved`), and no margin counts until a state datagram has
  acknowledged an input datagram sent since, because by the ones before it the estimator could
  not tell a client that is still late from one that has moved. The margins after it count
  whatever the client did. So a clock that landed on the tick after its newest is judged as
  any, a move that did not cure the drift is followed by another snap, and a caller that drops
  the answer or never moves is told again for as long as it is late, each time a flight and
  eight ticks after the last: every twenty to thirty ticks. Where the packer has heard of that
  input datagram and not yet of the tick that took it, one or two margins from before still
  count: a snap needs eight ticks of them.
- **A client that is moved lands on the margin aimed at.** The lead carries at the least the
  margin that the datagrams sent ask for, whether or not the margins reported have asked for it
  yet. A snap that landed short of the target by more than the limit was followed by the next,
  without end for twenty datagrams a second over nine ticks each way.
- A server that runs the ticks it owes answers with margins that fall, and a client is not early
  by them: its sixteen ticks count anew from each margin lower than those before it.
- A server that cannot hold its rate looks to the estimator like a client whose clock runs fast,
  by more than the three hundredths that the rate brings back. Every client is then told to snap
  for as long as it lasts: some 15 times a minute at 95 percent of the rate, 41 to 46 at 90 and
  about 100 at 75. Next to no input is lost by it, but each snap is a resync of the prediction
  world. At 98 percent there is none.
- One change of the delay costs one snap, and two where it is so large that the clock is moved
  before any datagram has been the new way round (from about twelve ticks up); a change of the
  way back alone costs none. A client that stood still costs one.
- Inside the limit the rate brings the margin back: 15 thousandths a tick of error, smoothed
  over 32 ticks, and a trim that settles on the difference between the two ends' clocks. That
  is not free: the rate recovers 1.8 ticks a second at the most, so a delay that grows by
  three or four ticks costs the inputs of a second or two (the table below), more than a snap
  does. The limit is four and not more for that reason: a client that stood still for half a
  second is some twenty-five ticks late, and has to be on time again within one.
- The margin aimed at follows the datagrams sent. `target_margin`, two, is for a client whose
  every tick leaves in a datagram of its own. Where a datagram carries `n` new ticks, because
  the frames are longer or fewer datagrams leave, the first of them waited `n - 1` ticks for
  it and waits as long again if it is lost, so the client is held `2(n - 1)` ticks further
  ahead: four at thirty frames or thirty datagrams a second, six at twenty datagrams.
- The estimator works in simulation time. It is told the replicated scale by the network half,
  which has it by tick where it observes the datagrams: `Steering::time_scale` at each
  `ServerMessage::TimeScale`, and at each full frame for the frame's own tick. The received
  time then advances by the scaled rate and stands still in a pause, the lead is as many ticks
  as the server runs in it. The client is told of a scale a flight late, and a lead at half
  speed is half as many ticks, which the return to full speed asks back at once. So a slower
  server's clients are held further ahead by what its scale saves of the reach, four ticks at
  the most: no more than the limit, since a client over a long link was otherwise told to snap
  for as long as the scale lasted. What a change of scale moves past that is a drift like any,
  and so is most of what a scale over full speed moves: up to two snaps for a scale that lasts
  five seconds.
- **The estimator decides which ticks a client sends, so in a recorded session of one process,
  where the client's end is part of the run, its floats reach hashed state through the
  inputs.** It uses `+`, `-`, `*`, `/`, `floor`, `round` and `clamp` alone, each of which has
  one right result on every target: nothing whose last digit a platform's maths library
  chooses, and no `mul_add`.
- What it holds, in the model of `src/client/tests/link.rs`: a client whose clock is half a
  percent slow and a quarter of whose frames wake late, over three ticks each way where nothing
  else is said, with one datagram in a hundred lost. **The figures are readings,** over eight
  seeds and both orders of a frame; after each table is what the committed tests hold of it.
- The range supported, every one of its frame rates with every other column, as the most inputs
  lost in ten minutes by any seed. No seed snapped. The worst, 1.6 a minute, is 25 frames a
  second with 20 datagrams; at 30 frames and more it is 1.2 at the most.

  | Datagrams a second | Jitter | 25 frames a second | 30 | 60 | 144 | 240 |
  |---|---|---|---|---|---|---|
  | 60 | none | 0 | 0 | 3 | 0 | 1 |
  | 60 | to 25 ms | 1 | 0 | 3 | 2 | 2 |
  | 60 | to 50 ms | 1 | 1 | 11 | 9 | 11 |
  | 30 | none | 4 | 4 | 4 | 1 | 1 |
  | 30 | to 25 ms | 2 | 7 | 3 | 2 | 2 |
  | 30 | to 50 ms | 9 | 12 | 6 | 3 | 6 |
  | 20 | none | 10 | 7 | 5 | 2 | 6 |
  | 20 | to 25 ms | 14 | 6 | 3 | 2 | 6 |
  | 20 | to 50 ms | 16 | 5 | 8 | 5 | 5 |

  Held, for each cell, over two seeds: no snap, and four inputs at the most in one minute.
  `ClientConfig` accepts the rates of datagrams between these too, and under jitter to 50 ms some
  of them cost more, without a snap: up to about five inputs a minute at 50 datagrams, and four
  or five at 55, with sixty frames and more. No test holds that. Twenty frames a second lie
  outside the range: a frame that wakes late there owes more than the four steps a pacer grants
  it (`CATCH_UP_CAP`), the ticks past them are never sampled, and the client is set back and
  moved again for as long as it lasts.
- What happens once, at sixty frames and sixty datagrams a second:

  | Once | Inputs lost | Snaps |
  |---|---|---|
  | 3 or 4 ticks more up | 22 to 94 | 0 or 1 |
  | 5 or 8 ticks more up | 23 to 34 | 1 |
  | 5 or 8 ticks more each way | 29 to 94 | 1 |
  | 15 ticks more up, each way | 69 to 73, 97 to 102 | 2 |
  | 5, 8 or 15 ticks more down | 0 | 0 |
  | 6 or 15 ticks fewer each way | 0 | 1 |
  | The server stands 0.1, 0.3, 1 s, at 2 to 8 ms for each tick owed | 0 or 1 | 0 |
  | The client, or its frame loop, stands 0.1 s | 19 to 98 | 0 or 1 |
  | The same, 0.2 or 0.3 s | 19 to 23 | 1 |
  | The same, 1 s, 3 s | 60 to 63, 180 to 193 | 1 |
  | A pause, or a tenth to nine tenths of the speed, for 5 s | 0 or 1 | 0 |
  | One and a half times, twice the speed, for 5 s | 24 to 72, 26 to 54 | 0 or 1, 2 |
  | Over 12 ticks each way: a pause, or nine tenths | 0 to 2 | 0 |
  | Over 12 each way: three quarters | 7 to 62 | 0 |
  | Over 12 each way: a tenth to half | 37 to 42 | 2 |
  | Over 12 each way: one and a half times, twice the speed | 50 to 101, 61 to 106 | 2 |

  Held for each row, over four seeds: the snaps as its most, and a bound of the inputs somewhat
  over these. Held besides: a client that joins over 1 to 30 ticks each way, at 25 to 144 frames
  and 20 to 60 datagrams, settles, and is told to snap twice at the most where it reads the clock
  first. A client's hitch of a tenth of a second can cost more than one of three tenths: it lands
  inside the limit and is paced out.
- Past these, as readings alone: jitter costs more by the millisecond, up to sixteen inputs a
  minute at 66 ms and up to a hundred and eleven at 100. A server that stands longer than its
  places last costs the ticks past them: some twenty at a second and a half and 2 ms a tick, and
  sixty to eighty with three snaps at 8 ms. A round trip is measured up to four seconds
  (`InputSender` remembers 256 datagrams), but the steering settles only where it is under about
  1.3 s: a jump to 1.2 s, which a test holds, costs some 180 inputs and two snaps. From 1.4 s on
  the rate, which hears a round trip late, swings, and a fifth to a third of the inputs, more in
  some runs, are lost for as long as the delay lasts.

### The server end

- **A connection.** `ServerEvent::Connected` carries the key its handshake presented.
  Nothing but the idle receipt is sent to a connection, and its samples are dropped,
  until `ServerSession::admit`. `app` owns the table from key to seat: it admits a
  connection whose key holds a seat at once, and one whose join it applied once the
  player has its entity. A transport that answers no key for a connection it reported is
  closed by the network half and never reported. A connection that is over by the first
  `poll` that would report it is not reported either, so that `app` gives no seat to one
  whose end the session half holds by that `poll`: every connection a `poll` reports made can
  be admitted until the next. One that ends between the `poll` and the `admit` still takes the
  seat, and the next `poll` reports its end.
- **A seat taken.** `admit` of a player another connection is admitted as ends that
  connection with `EndReason::SeatTaken`, by the session half's own hand: its queue goes
  at the call, the end goes to the network half from the call, and nothing more is
  reported of it but its `Disconnected` with `Ended::Local(SeatTaken)`, whatever the
  packer still appends for it; the new connection is answered as a join is. No `Unready`
  is reported for a connection that ends: the readiness of its player is `app`'s to
  withdraw, and no late `Ready` of the old connection sets it again.
- **Order `app` keeps.** Once a tick, ascending: `inputs(t)`, the tick, then between runs
  `gathered(frame of t)`, then every `cut` it answers at that tick, before `gathered` of a
  later tick. `cut` takes no tick: the session half stamps the answer with the tick of
  the frame it was last given and returns that tick, so an answer cannot name another
  tick than the world stands at, and a frame that runs several steps or none is safe.
  `document` and `refuse` come whenever the background work ends, and in a recorded run a
  fixed number of ticks after the cut. `PackerTask::run` is called at least once a send
  interval, with a `now` read just before the call.
- **The tick that answers a cut** is where a join's documents are exported, which is
  after the tick the join applied in. `app` records the tick `cut` returns as one of the
  owner's "every tick that applies a join or a leave", so that the bound on those ticks
  is measured over the join's heavy tick and not only over the tick that applied it.
- **The packer** is stated below. `PackerTask::run` gives it the mailbox in order, calls
  `pack(now)`, appends the datagrams and ends to the network half's mailbox and the rest
  to the session's.

### The packer

Its rules for an entity (the whole send, the delta against the acknowledged tick, a claimed
entity exact, moves, removals, tombstones by handle and by key, the priority accumulator,
the cap on entities named and what it holds unnamed) and for a region (what opens it, what
leaves it before it opens) are `crates/net-host/README.md`'s, "Interest and the packer",
"What opens a region" and "What leaves a region before it opens". `crates/net-host/tests`
runs a model of them, and of the rules below for a document that arrives late, a second
request, a gather that starts over and a table replaced after a cut
(`tests/full_frames.rs`). What this crate adds:

- **The mirror.** Every replicated row of every entity the gathered frames named, by origin
  key, with the region it resides in, the tick since which it has, its transient components,
  the player that has claimed it, and for an entity that came from a predicted spawn the
  `NetId` bound to it. The last two are what the frames state (`StagingFrame::claims`,
  `StagingFrame::binds`) and come from nowhere else: the packer gives a claim to
  `ClientInterest::set_claimed` for each client that names the entity, at the frame that
  states it, and after each `enter` of an entity the mirror has claimed by that client's
  player. A frame that states another player than the mirror has is a claim written over
  another: at that frame the packer takes the claim from the client of the player that had
  it and gives it to the client of the one that has it. The frames state such a write
  because the gather reads `ClaimedBy` itself and not the structural log, which records none
  (`lactose-net-api`'s README, "The gather"). A frame `app` merged from two may restate a
  claim the mirror has, or leave out that an entity it despawned and spawned again is
  unclaimed. So the mirror forgets an entity's claim at its `Despawned` and at its `Spawned`
  entry, before the statements are read, and `ClientInterest::set_claimed` ignores an equal
  claim. It carries the fact. Who may claim what, and what two players' claims of one body
  mean, is left to a decision of its own and not decided here. A full gathered frame
  replaces the mirror, and every admitted client then wants a full frame.
- **Who decides relevance.** The packer. At each gathered frame a client *wants* the
  regions within `policy.radius` of the region its own entity resides in by the mirror,
  as `RegionAtlas::within` measures, less the regions unavailable to it within the last
  `CUT_RETRY_TICKS`; the set stands as it was while the entity is not in the mirror or its
  region not in the atlas. A wanted region the client's `RegionInterest` lacks, and that no
  outstanding request names, is asked for: one `CutRequest` a client a frame, `full` unset.
  A region in the interest that is no longer wanted leaves: its `Irrelevant` is queued,
  stamped with the frame's tick, `RegionInterest::leave` is given the message's sequence,
  and `Unready` is reported if it was ready. None of this happens for a connection from
  the request of its full frame's cut, or from a full gathered frame, until that frame is
  queued: its relevance stands.
- **A cut.** `Cut { request, tick, .. }` is honoured only if `tick` is the tick of the
  gathered frame given last; otherwise it is void, counted, and asked again under a new
  id. A server end's session half stamps that tick itself, so a cut is void only for a
  packer driven by hand. For a region entering, the packer calls
  `RegionInterest::send(region, tick)` at the cut, so before it absorbs a later frame,
  and queues the region's `Relevant`, stamped `tick`, when its document arrives. The
  region opens at the `ClientReady` that echoes that stamp, and `Ready` is reported then. A
  `ClientReady` that comes before the document or the full frame is queued echoes nothing the
  client was sent, and is ignored.
- **A document that arrives late.** One rule, for `Document` and `Refused` alike: it
  counts only if the connection's interest still holds its region, unopened, under the
  stamp it was cut at, and for a full frame's only while no later full frame was cut for
  the connection. A region that left, was cut again, or was replaced by a full frame
  since its cut has let its document go: the document is dropped and counted
  (`stale_documents`). Queued instead, it loads a region the server has let go, or one
  the client holds. `app` is never told that a request was let go, and hands over every
  document it finishes: that costs a diff nobody wants and nothing else.
- **What waits behind a document.** Everything about a region after its cut waits behind
  the message that carries its document. An `Assets` or a `Mode` stamped after the cut is
  queued directly behind the region's `Relevant`, the last of each alone, and never
  before it; one stamped at or before the cut is in the document and is not sent to that
  client. An `Irrelevant` does not wait: a region that leaves before its `Relevant` was
  queued has its `Irrelevant` queued at once and its document dropped when it comes, and
  a client changes nothing for an `Irrelevant` of a region it does not hold. Everything
  queued for a connection after its full frame's cut waits behind that frame: from the
  cut to the frame's queueing the packer queues the connection nothing, and when the
  frame is queued it queues behind it, in the order given, each time scale, failure and
  region's change stamped after the frame's tick; what is stamped at or before it is in
  the frame, and is not queued though it was given after the cut. An `Irrelevant` that the
  session gives between the two waits like the rest, and the region leaves behind the frame.
  Nothing is queued to a connection before its first full frame's cut. A time scale or a
  failure stamped after the tick of that cut, and given before it, is queued behind the frame.
- **A full frame.** A client wants one when it is admitted, when its `ResyncRequest` arrives
  and at a full gathered frame. From a full gathered frame until the frame's cut it is sent
  no state datagram, since the mirror its handles name was replaced; while a request waits it
  is sent them as before, under the epoch it has, and a client admitted and not yet cut its
  first frame has no handles and is sent none. Between the request of a cut and its answer it
  is sent none either: the answer names the tick of the frame given last, and a client that
  staged a state datagram of that tick, and awaits no frame because a gather's answered its
  request on the way, would be handed a full frame no newer than what it staged. The packer
  asks for the cut (`full` set, every wanted region) once the connection holds a place, and
  for an admission not before the mirror holds the player's entity in a region of the atlas.
  At the cut it replaces the client's interest in one call, `ClientInterest::resync(tick,
  regions, entities)`: `regions` are the request's but for those answered unavailable, and
  `entities` every entity the mirror has residing in them but for those too large for a
  datagram, each with the receiving player's claim: the player's own entity first, then those
  it has claimed, then the rest, each in ascending key order, so that what the cap on
  entities named leaves unnamed is never the entity `JoinAccepted` names. The keys of those
  too large for a datagram the packer puts into `unnamed` itself, after the call, which
  empties the set, and before it takes a later frame: each then stands as a key the cap
  refused does, residing in a region the frame opens, placed on the client by that region's
  document and owed its end by key. It reports `Unready` for each region that was ready and
  takes the frame's spawns and statements from the mirror as it stands, at `tick`, for the
  entities the interest then names. The frame carries the interest's new epoch, and so does
  every state datagram packed from the cut on, which the client drops until it has staged the
  frame. When the last document has arrived the packer queues `JoinAccepted { player, tick,
  entity }`, if the connection has not been sent one, then the full frame, then what waited
  behind it. `JoinAccepted` is the first message a connection is sent. Both are of one tick:
  documents and spawns are never of two. The packer may run more than once at one tick, as
  when the server's frame runs no step, and the client may ask between two of the runs. So a
  connection that was sent something of the gathered frame given last, a state datagram or a
  frame cut at it, is given no place before the next: its request's answer would name that
  very tick.
- **A frame nobody asked for, and a second request.** A full gather cuts a frame for
  every admitted client, which none of them asked for; and a client may ask while a frame
  is on its way. Neither ends a connection. A client stages every full frame it is
  handed, and the epoch keeps each state datagram with the frame whose handles it names,
  so one packed after a cut is never staged against the mirror of the frame before. A
  client's network half sends no request while it awaits a frame, and a request from a
  connection that wants a frame already changes nothing.
- **The player's own region.** No full frame goes out without it: the frame would lack
  the entity `JoinAccepted` names. If it is answered unavailable or refused, the request
  is void, the place is given back, and the connection asks again after
  `CUT_RETRY_TICKS`, behind those that asked meanwhile. That is for a cut that asked for the
  region and was refused it: one refused when it was not yet the player's own is asked for
  again at once. A server whose region cannot load
  ends the connection itself (`ServerSession::end` with `JoinEnded`).
- **The join budget.** A connection that wants a full frame is given a place when one is free,
  in the order of asking: the order in which the packer took the inputs that made each ask,
  and ascending `ConnectionId` among those one input made ask (`Packer::joining` and
  `Packer::waiting` read both). One that must wait for the next gathered frame, as above, lets
  those behind it by, and not for one tick alone: the receipt that frees a place usually comes
  after the tick's datagrams have left, so a client that asks for a resync is passed each time a
  place comes free that way, for as long as others ask. The place is not held back for it: a
  server that does not tick gathers no next frame, and would answer no join. A place is held from the request of the frame's cut to the
  report of the frame's delivery, and the connection is sent fragments at
  `JoinBudget::packets_per_second` from the frame's first fragment until then. It is given
  back at that report, at the connection's end, when the request is void for the player's own
  region, and past the limit below; it is held for no client's load. Outside a place, a
  connection's fragments leave at its send rate, beside its state datagrams;
  `SendBudget::bytes_per_packet` is the state datagram's and bounds no fragment.
- **A place held without progress.** A place makes progress when its cut is answered, when a
  document or a refusal of it arrives, when its frame is queued, and when a receipt covers a
  fragment anew or reports a message. A place with none for `UNREPORTED_STALL_SECONDS` of the
  instants `pack` is given ends its connection: with `JoinEnded` if its frame was never queued
  (a cut nobody answered, a document never handed over or refused: the server could not make
  the frame), and with `Protocol` if it was (the channel's own stall). So four connections
  that report nothing hold the four places for twenty seconds and no longer. Until the frame
  is queued no receipt is progress, since it is of an earlier message. Progress alone keeps no
  place for ever. A place is given back `UNREPORTED_STALL_SECONDS` and three times the time
  its frame's fragments take at `JoinBudget::packets_per_second` after the frame was queued,
  whether or not a fragment of it has left: one queued behind messages that a client reports a
  fragment at a time may not begin while they last. It is given back and counted
  (`places_outlasted`); the connection stays, and the rest of its frame leaves at its send
  rate, as any connection's fragments do outside a place: the packer serves them from that
  connection's `SendBudget`, beside its state datagrams, and the channel's own limits still
  hold for it. The connection takes no place again for that frame. When it next wants a full
  frame it asks as any connection does, at the back of the order of asking. So a client that
  reports one new fragment every nineteen seconds holds a place for twenty-one seconds from
  the queueing of a join's frame of 27 fragments and for 71 from that of the largest a message
  carries, at each place it takes and however many of its earlier frames are still on their
  way, not for minutes or hours; and a slow honest client loses the faster rate and nothing
  else.
- **How often a client may ask.** A `ResyncRequest` asks for a place no sooner than
  `RESYNC_SPACING_TICKS` gathered frames after the cut of the last full frame the
  connection asked for. The frames of an admission and of a full gather are not delayed
  and do not count, so the first request after a join asks at once. One that arrives
  sooner asks when they have passed and is not dropped. Until its frame's cut is asked for
  the connection is sent its state datagrams as before: a client that awaits a frame drops
  them, and its clock observes them; one whose wait a gather's frame has ended stages
  them. A frame is one the connection asked for when a `ResyncRequest` was what made the
  connection want it; a request that waits when a full gather comes is answered by the
  gather's frame, which does not count. With `MAX_FRAMES_UNREAD`'s request, which a
  client sends only once its session polls again, a client nobody reads costs no frame
  and one that returns is cut one at once.
- **A document refused after its cut** (`Refused`). For a full frame the request is void
  and is made again without the region, which is unavailable to the client for
  `CUT_RETRY_TICKS`; the connection keeps its place, unless the region is the player's
  own. Every refusal of a request that the packer takes before its next `pack` leaves
  its region out of the one request made again, which counts once; a later one, of the
  void request, is dropped. For a region entering, the region leaves as above: an
  `Irrelevant` the client never saw a `Relevant` for unloads nothing.
- **A full frame cut again.** A full frame's request is made again, with a region left
  out, when a document of it is refused and when the frame does not fit a message. A
  region left out stays out until the frame is queued, however long the rounds take, and
  for `CUT_RETRY_TICKS` from the cut that left it out if that is later, and then enters as
  any region does, in a message of its own; but one that has become the player's own
  meanwhile, as at a respawn, is in the next request, as in every one. One frame's request
  is made again at most `MAX_FULL_FRAME_RECUTS` times, and the last of them asks for the
  player's own region alone, whatever was refused or left out before. So a frame is cut at
  most four times for one place. If the player's own region alone is refused, the place is
  given back as above; if it does not fit, the connection ends.
- **What does not fit.** Whatever the caps allow has a fate that leaves the client
  consistent with the server, and only one of them ends a connection.

  | What | Its fate | Counted |
  |---|---|---|
  | A full frame that does not fit a message (`compress` refuses it) | The request is void and is made again without the region farthest from the player's own as the atlas measures, the greatest `RegionId` among equals; that region is unavailable to the client for `CUT_RETRY_TICKS` and then enters as any region does. A region left out stays out until the frame is queued, however long the rounds take. The request made again for the `MAX_FULL_FRAME_RECUTS`th time is for the player's own region alone. The connection keeps its place | `too_large` |
  | A full frame of the player's own region alone that does not fit | The connection ends with `JoinEnded`: it is the least a join needs, and a frame cut `MAX_FULL_FRAME_RECUTS` times again has come down to it | `too_large` |
  | A region's `Relevant` or `Assets` that does not fit a message, or one of more than a fragment that would not leave the channel the reserve below | The region leaves that client's relevance as any region does, the player's own too, and is unavailable to it for `CUT_RETRY_TICKS`; what waited behind its document is dropped. A region that never fits is never loaded by that client, whose player the server holds at its border | `too_large` |
  | An entity past `MAX_ENTITIES_PER_CLIENT` | Held unnamed (`ClientInterest::unnamed`) and entered, in ascending key order, as handles come free. Its destruction or its leaving is owed by key meanwhile, so the client's copy from the region's document is stale and never a ghost | `over_cap` |
  | An entity whose largest send does not fit one state datagram (`wire`, "What must fit"): the larger of its spawn with its move and of every component as a row, each beside its removals and its statement | Held unnamed the same way and not entered while it does not fit. One that comes to exceed the limit while named, by a component added, is sent a `Left` tombstone that names the region it resides in, which releases its handle and its slot and leaves the client's copy standing, and is then held unnamed. The packer puts its key into `unnamed` itself, after the `leave`, and again after each `resync`, which empties the set | `oversize` |

- **Room in the channel.** A channel holds `MAX_UNREPORTED_BYTES` that its client has not
  reported, 3,515 fragments, and one that is asked to hold more ends its connection. A client
  that reports slowly is not to end by its regions, so they keep a reserve: a region's document,
  or a table of more than a fragment, is queued only if a message of the greatest length, 1,024
  fragments, still fits behind it, which a full frame may be. No region is asked for while there
  is room for less than two such messages, or its document would be made and dropped once a
  second for as long as the client is slow. A change that takes one fragment, as every `Mode`
  does, is queued whatever the reserve: a region leaves by a message as large. So a client whose
  reports come late loads its regions as it has room for them, and loses none that it has but
  to a table of more than a fragment that finds no room.
- **What goes to everyone.** A time scale and a stamped failure are one message to each
  admitted client whose first full frame has been cut, behind that frame. A client
  admitted later learns the time scale from its full frame and is not sent earlier
  failures.
- **A region the server lets go.** `Irrelevant` from the session says the server no
  longer holds the region: it leaves every client's relevance as above and is unavailable
  for `CUT_RETRY_TICKS`.
- **What an update leaves out** (D204). `PackerConfig::unclaimed_omits` names the components a
  client does not read of an entity it does not predict. An unclaimed entity's update, the rows
  changed since the tick the client acknowledged, holds a row of one only if the entity gained the
  component since that tick; the mirror keeps the tick of each gain beside that of the last
  change. So the row is in each update until the client acknowledges one sent since the gain, four
  of them for an entity sent every second tick and acknowledged six ticks late. A change of its
  value alone makes no entity due: no datagram names the entity for it, and it gathers no
  priority. All else is as without the list: a spawn, a full frame, the whole send that follows a
  move or a change of claim and every send of a claimed entity hold the row, and a removal is
  sent. So a client's row of such a component is as old as the last of those, its components are
  always the server's, and the first full frame makes every row equal again. An empty list leaves
  out nothing. The wire does not change with it, nor what a client accepts. The packer does not
  check the keys: that of the schema's transform would stop the movement of every unclaimed
  entity, and one the registry does not have leaves out nothing. Whoever builds the configuration
  from a registry refuses both.
- **Who is sent first** (D204). An entity that is due gains its weight with every frame gathered
  and the datagram takes the highest sums, ties in ascending key order. A claimed entity weighs
  64 and one that ended or left 16. An unclaimed one weighs 128 while it stands within eight
  metres of the player's own entity and 12 within thirty-two, and else by its region: 4 in the
  player's own, 2 in one beside it and 1 beyond. The two translations are read from the mirror's
  rows of the schema's transform and the square of the distance is compared, in the scalar's own
  arithmetic, so every target orders alike. A player whose entity is gone, or has lost its
  transform, is told from where it last had it; one whose entity never had a transform, and an
  entity without one, go by region alone. The player's entity is the one `Admit` names. Every
  weight is above zero, so what is due is sent at last however many stand near.
- **What is counted of it.** `PackerCounters` holds, for the claimed, for those within eight
  metres, within thirty-two and the rest, the entities sent and the waits between two sends of
  one entity to one client, by `WAIT_TICKS`: of at most 2, 4, 6 and 8 ticks, and longer. A wait
  counts where both of its sends fell at one distance; a full frame, and the entity's end for the
  client, begin anew. A wait within eight metres that ends while more than sixteen unclaimed
  entities stand there is in `close_in_crowd` and not with the others: the budget does not keep
  four ticks for so many, and an operator tells that case from a budget cut too small.
- **A send interval.** Each admitted connection is sent at most one state datagram every
  `1 / SendBudget::packets_per_second` of the instants given, one only when a frame was
  gathered since its last, and none from a full gathered frame until the connection's
  full frame is cut, none between the request of a full frame's cut and its answer, and
  none before the cut of its first: a state datagram's tick is the
  tick of the frame given last, and a client stages none whose tick is not after the
  newest it staged. What did not fit, and what was lost, goes
  in a later tick's datagram by its priority. A server that does not tick sends no state
  datagram, and the idle receipt keeps its connections (`IDLE_RECEIPT_MILLIS`).
- **A client that acknowledges nothing.** What ended or left is owed to a client until a datagram
  that says so is acknowledged, and every state datagram walks and sorts what is named and
  owed. A client for which the two together pass twice `MAX_ENTITIES_PER_CLIENT` is given a full
  frame as if it had asked for one, under the same spacing and for a place in its turn, and is
  owed nothing after its cut. Between two such frames it is owed what the server destroys or
  moves away in `RESYNC_SPACING_TICKS`, and in what it waits for its place. An honest client
  meets the rule too, by a move or a churn that owes more at once than its budget tells. Read in
  a test build, at the default send budget, over entities of one small component: with 1,200
  destroyed a second it is cut none, bursts of two seconds' loss among them, and from 1,800 it is
  cut again and again, 7 times in 40 seconds at 3,600, a rate that ends its connection without
  the rule; and a player that jumps three regions every 330 ticks, of 3,000 entities each and at
  a radius of one, is cut 8 frames in 10 jumps, its own region unready for 243 ticks in all
  against 74 without the rule. The scenes of today, of about 300 entities, are far from both.
- **What ends a connection.** The player's own region alone not fitting a message, and a
  place whose frame the server could not make in time, end it with `JoinEnded`. A receipt
  the channel refuses (`ChannelSender::receipt`), a sender past `MAX_UNREPORTED_BYTES` by a
  message that is no region's document and no table of more than a fragment, and a channel
  that stands still end it with `Protocol`.
- **What it was read at.** Over `walkers` with 32 players from tick 604 on: 305 entities in
  sixteen regions, all of them relevant, 256 of them walkers in the players' own, the default
  budgets, and a link of 100 ms round trip, 8 ms of jitter and 1% of loss each way. What each
  client is told is read by an ignored test, `crates/app/tests/told.rs`, over 1,200 ticks
  after the joins, with `Velocity` and `AnimParams` left out; sizes and ticks, which no load
  moves. The join was read before D204, by a probe that is not kept, and D204 changes no byte
  of a full frame.
  - *A join.* The full frame is 521,176 bytes, and 28,834 to 29,519 as one zstd frame, 25
    fragments. Alone, its last fragment leaves 28 ticks after the join and the client has the
    frame whole after 31, in each of twelve joins. With eight joining at once, in twelve
    rounds, the first four's last fragments leave after 28 or 29 ticks and the other four's
    after 64 to 81, and the last client has its frame whole after 85. The probe made the
    documents in the tick that asked for them; what a server's background work takes comes on
    top of each.
  - *A state datagram* is full, 1,091 bytes, and names 17 entities where with nothing left out
    it names 6.6. No byte of `Velocity` or `AnimParams` is sent after the join's frame, where
    they took 223 and 278. `AnimState` takes 360 of the bytes, where it took 127, and the
    quantised `Transform` 214, where it took 92; heads, handles and keys are the rest.
  - *Between two sends of a walker's transform.* A player in that content is a row of the sketch
    with no transform, so each client is told of the crowd by region alone: 48 ticks on
    average, 0.8 seconds, where 111 with nothing left out. Admitted with a walker for its
    entity instead, a client is told a transform within eight metres every 4.3 ticks, within
    thirty-two every 32 and of the rest every 75. Those means hold the ticks a walker stood
    still, when its transform does not change and is not sent. Every one of the 118,985 waits
    between two sends of an entity within eight metres was of four ticks at most, and none ended
    in a crowd of more than sixteen.
  - *Every entity changing at every tick.* The scenes of `src/pack/tests/rates.rs`: 256 entities
    on a grid of six metres round the player's own, claimed one, four of them within eight
    metres of it, and more put beside it; the default budget, no loss, 1,200 ticks. The waits in
    ticks, the mean and the longest:

    | Within 8 m stand | There | Over 6 there | Within 32 m | Beyond | The claimed one |
    |---|---|---|---|---|---|
    | 4 | 3.9, 6 | none | 33, 46 | 96, 106 | 6.4, 10 |
    | 16 | 5.7, 8 | 1.1% | 46, 68 | 134, 162 | 11.0, 14 |
    | 20 | 5.9, 8 | 3.4% | 55, 74 | 165, 194 | 11.7, 16 |
    | 40 | 8.9, 12 | 96% | 86, 116 | 260, 288 | 17.1, 24 |

    So six ticks hold for sixteen near and still for twenty, and not for forty, and every entity
    that stands near is paid for by all the others.
  - *A tenth of what a set needs.* Sixty entities that all change at every tick, the claimed one
    among them, at 160 bytes a datagram: the longest wait of any is 254 ticks with four within
    eight metres, 601 with twenty and 1,033, seventeen seconds, with forty. None waits for ever.
  - *A pass of the packer* for those 32 clients takes 0.74 ms at the median by region and 0.85
    from a walker's place, 0.87 and 1.00 at the 95th percentile, where the packer before D204
    takes 0.65 and 0.77: release, on the Apple M1, two readings of each by turns at load
    averages of 7 to 12. Beside other builds, at 17 to 34, each takes 1.0 to 2.1 ms at the
    median and they are not told apart. The 0.54 ms read before D204 was at 2.4 to 2.7.
    Steering and no gate.

  That content has no character and no capsule, and nobody crosses a border.
- `pack` serves connections in ascending `ConnectionId` order and keeps every map by key,
  so its output is a function of its inputs, their order and the instants.

### The client end

- **Events.** `Connected`, then `Accepted`, then frames, then `Ended`, which is last. A
  dial the server refuses yields `Ended(Ended::Transport(Refused(..)))` alone.
- **A resync.** `ClientSession::resync` reaches the network half at its next pass, which
  sends the request and tells the receiver, unless the receiver awaits a full frame
  already: the request is then dropped and counted, since the frame on its way answers
  it. So `app` asks as often as it has a reason (two loads refused in one hold, a clock
  snap during a resync) and keeps no state for it. Frames staged before the pass are
  still reported, a full frame among them, and are ordinary frames; what the caller may
  rely on is that a full frame cut after the server took the request follows.
- **A full frame at any time.** A `Frame` whose `StagedFrame::full` is set replaces what
  the client holds, whether the client asked or not.
- **Frames nobody reads.** At one more than `MAX_FRAMES_UNREAD` frames waiting for
  `ClientSession::poll`, the network half drops every frame that waits, keeps the other
  events, counts the frames (`overrun`), stages nothing more, and asks for a resync with
  `BehindCatchUp` at its first pass after the session's next `poll`: while nobody reads,
  it asks for nothing. From the drop the receiver awaits a full frame as after a request,
  and the request goes only if one is still awaited at that pass: a frame the server sent
  unasked meanwhile is staged and ends the wait. The next frame the session reads is a
  full frame. A window held for ten minutes is cut one frame, when it is let go; asked at
  the drop, it was cut one every `RESYNC_SPACING_TICKS` for as long as it was held, each
  dropped unread in its turn.
- **Leaving.** `ClientSession::leave`, and dropping the session half, send
  `EndReason::Left` and close the end.
- **Closed.** `ClientSession::closed` is true once the network half is closed or was
  dropped. `Ended`, with why, may still wait: a caller polls once more and reads it
  before it dials again, so a client told `SeatTaken` does not take the seat back.
- **The receiver** is stated below. The network half gives it each message the channel
  hands on and each state datagram that parses, and reports what it took.

### The receiver

It keeps `crates/net-host/README.md`'s "Handles and packets" and "The interpolation
buffer", which `crates/net-host/tests` runs a model of. What this crate adds:

- It stages no state datagram from its creation, and from `request_full`, until a full
  frame arrives. A full frame is staged whenever it arrives, asked for or not: it clears
  the handle mirror and releases every slot, then is staged as one frame; reliable
  content stamped at or before its tick is dropped, being in it; and its epoch is from
  then the one a state datagram must carry.
- A region's change, a stamped failure and a time scale are *pending* from the return of
  `Receiver::message`, in arrival order. A state datagram of tick `T` that is staged
  takes with it every pending entry stamped at or before `T`: changes into
  `StagedFrame::regions`, each `Relevant` with its stamp; failures into
  `StagedFrame::failures`; the last time scale into `StagedFrame::time_scale`. If that
  would put two changes of one region in one frame, the changes before the second are
  staged alone, at `T`, and the datagram is dropped and counted `split`.
- A state datagram is staged only if no full frame is awaited, its epoch is that of the
  last full frame staged, its tick is after the newest staged and every entry keeps the
  handle rules. One of another epoch was packed for the handles of the frame before or of
  one still on its way: it is dropped whole and counted `other_epoch`. Only a staged
  datagram is acknowledged.
- A substituted tick that a staged datagram names is put in `StagedFrame::substituted` if
  it is after the tick of the state datagram staged before this one, or was put in that
  one's frame. The first state datagram staged after a full frame has none before it:
  every tick it names is put in, and `lactose-predict` skips those at or before its
  restart, the tick at which it popped the full frame. Any other tick is first told late,
  which `crates/net-api/README.md` forbids ("The staged frame") and a packer that keeps its
  rule never sends: it is left out of the frame and counted `late_substituted`, and the datagram
  is staged and acknowledged as without it, so the tick is one the client was never told.
  The receiver keeps the tick of the last state datagram staged and the bits of its frame
  for this, and a datagram that is not staged changes neither.
- A spawn is staged under its `NetId` with its origin, and the handle mirror holds the
  entity under `WireSpawn::key`: the origin if it has one, which its rows, moves and
  tombstones are then staged under.
- A spawn of an entity the receiving player has not claimed is given a slot, and a spawn
  is never staged with `slot: None` for want of one: `Receiver::state` fails and the
  connection ends (`MAX_ENTITIES_PER_CLIENT`; the project review's finding 20).
- A tombstone by key is staged in every case and does to the mirror and the released
  handles what `crates/net-host/README.md` states.
- A quantised transform is staged as the component's exact bytes, with the origin added
  of the region the mirror has the entity in once the datagram's spawns and moves are
  counted, and pushed to the entity's slot as a `ReceivedState`, with the phase the
  `PhaseForm` reads from the same entity's phase component as last received.

### What each error does to a connection

| What happens | At | What it does |
|---|---|---|
| A datagram does not parse, or is of a kind its direction does not carry | either network half | Dropped whole and counted; changes nothing; not acknowledged |
| A state datagram breaks a handle rule, carries another epoch than the last full frame staged, or has a tick not after the newest staged | the receiver | Dropped whole and counted; not acknowledged |
| An input datagram or a receipt arrives while its connection has the cap waiting in the mailbox it is for | the server's network half | Dropped and counted, as one lost on the link |
| A receipt older than one already applied | a channel sender | Ignored and counted |
| A document or a refusal for a region the interest no longer holds as it was cut | the packer | Dropped and counted |
| A `ClientReady` for a region or a stamp that the client was sent no document of | the packer | Ignored |
| More than twice `MAX_ENTITIES_PER_CLIENT` entities named and owed the end of, by a client that acknowledges nothing or too little, or by a move or a churn that owes more at once than its budget tells | the packer | A full frame is cut as if the client had asked for one; the connection stays |
| A `ResyncRequest` while a full frame is awaited | the client's network half | Dropped and counted; the frame on its way answers it |
| A `ResyncRequest` within `RESYNC_SPACING_TICKS` of the cut of the last frame the connection asked for | the packer | Waits for them, then asks for a place; the connection is sent its state datagrams until the cut is asked for |
| A full frame nobody asked for | the client | Staged as any full frame |
| A region's `Relevant` or `Assets` that does not fit a message, or one of more than a fragment that would not leave the channel room for a message of the greatest length | the packer | The region is unavailable to that client for `CUT_RETRY_TICKS`; counted; the connection stays |
| A full frame that does not fit a message | the packer | Cut again with its farthest region left out, at most `MAX_FULL_FRAME_RECUTS` times, the last of the player's own region alone; the connection stays |
| More than `MAX_FRAMES_UNREAD` frames wait for the session | the client's network half | The frames are dropped and counted, nothing more is staged, and a resync is asked for at the first pass after the session's next `poll` |
| A place in the join budget held for `UNREPORTED_STALL_SECONDS` and three times its frame's sending time from the frame's queueing | the packer | The place is given back and counted; the connection stays, and the rest of its frame leaves at its send rate |
| A fragment the channel refuses; a receiver that holds part of a message, or a message behind one it holds nothing of, and is sent no fragment it lacked for `PARTIAL_MESSAGE_SECONDS`; a sender no receipt advances for `UNREPORTED_STALL_SECONDS`; a message that does not expand or parse; a receipt whose `next` is past the sequence after the last message begun or past a message not sent whole, or with an entry for a message not begun, of another fragment count or that states a fragment not sent; a sender past `MAX_UNREPORTED_BYTES` by a message that is no region's document and no table of more than a fragment | either end | The end sends `EndReason::Protocol` `CLOSE_REPEATS` times, calls `disconnect` and reports `Ended::Local(Protocol)` |
| A spawn with no slot | the client | The same |
| A full frame of the player's own region alone that does not fit a message; a place in the join budget whose frame was not queued within `UNREPORTED_STALL_SECONDS` | the packer | The same, with `EndReason::JoinEnded` |
| `ServerSession::end`; `admit` of a player another connection holds; `shutdown`; `ClientSession::leave` | the caller | The same, with the reason given, `SeatTaken`, `Left`, `Left` |
| An end datagram arrives | either network half | The end calls `disconnect` and reports `Ended::Peer(reason)` |
| The transport reports `Disconnected` and no end datagram was heard | either network half | Reported `Ended::Transport(reason)` |
| The transport's `send` fails | either network half | Counted; the transport reports a connection that is over by itself |

A connection's end is reported once, by `ServerEvent::Disconnected` or `ClientEvent::Ended`,
and is the last event that names it: the session half reports nothing of a connection
after its end, whatever another part appended for it. A second end of one connection is
ignored. A session that polls between the packer's drop and the network half's next pass has
polled its last ("What the parts share"): the connections that live then are never reported
ended, though each client hears `Left` at that pass.

## Not in this crate yet

- A digest in place of an overlay, the client's overlay cache and `OverlayRequest`: no lane
  of milestone 4 builds them (decision 5.2). Kind `0x23` and overlay tag `2` are reserved.
- The repeat of a region's document inside a full frame's spawns: D200's probe found it
  makes the compressed frame larger, so a full frame carries each entity once, as a spawn.
- A wake for the network thread: it learns of what was handed to its half at its next
  pump. A buffer pool for datagrams: each is allocated by the packer and freed by the
  network half.
- `Transport::due`, a call by which a transport would say when its own timers next fire:
  an owner without a thread pumps at least every `MAX_WAIT` instead.
- State datagrams that carry the header alone for a client that has no first frame yet,
  or whose mirror a full gather replaced. The packer sends such a client none before its
  cut. From the cut on it packs for it as for any, and the client drops what it is sent
  until the frame is staged; its clock is fed from the cut on.
- A request number echoed in a full frame. The epoch says which frame a state datagram
  belongs to, and a client needs no more of a frame than that it was cut after its
  request, which the order of the channel gives.
- An entity split across state datagrams, and a region's document split across messages:
  what does not fit has the fates of "What does not fit".
- Entities relevant everywhere. `RelevancePolicy` lost the field (D200): a full frame
  named such an entity wherever it resided, and a client that had not loaded its region
  refused the spawn. What needs one makes its region wanted, when a row asks for it.
- Who may claim what, and what two claims of one body mean: a decision of its own. This
  crate carries the claims the gathered frames state.
- Per-region dirty lists shared by co-located clients (architecture section 9.3) are the
  packer's own structure and show in no signature.
- Lag compensation's tick the client saw: a field of `PlayerInput`'s next schema
  (`crates/input/README.md`).
- An encrypted transport: decision 5.7 names what it is owed, above.
- The size of a UDP socket's receive buffer, which the standard library cannot set ("What
  waits in a socket").
- A bound on what a flood costs the network thread: a pump under one reads its bound of
  datagrams and is followed by the next at once. What it answers is bounded, 32 hellos a
  poll (`MAX_HELLOS_PER_POLL`).
- What the mutation harness cannot see: the memory zstd's own code takes to expand a frame,
  which its C allocator gives and no `TaggedAlloc` counts. It is one fixed context for each
  frame, freed with it, since the frame is expanded into room of this crate's; what a frame
  may ask of that room is counted.

## Proof

What is built is proved. Of `net-wire`'s part, and the harness that `net-transport` began:

| Where | What |
|---|---|
| `tests/wire.rs` | Every datagram and message out and back, drawn from a seed and at each field's bounds; the least size of each entry; what the encoder and the parser refuse, by the text's rules; one byte changed anywhere in a datagram, refused or another value's encoding; the substituted ticks over the wrap; the form and the hash that covers it. Each kind of datagram, the transport's among them, and each message in bytes written by hand from the text, every field another value: what a second build of the wire is held to. And a state datagram and a message that go out and back are read by a second reader as well, written from the text alone (`tests/common/reader.rs`). |
| `tests/frames.rs` | The compressed bytes, pinned, on a context that has compressed other messages; the caps of both ways; a frame that lies about its size, states none, carries a checksum or a dictionary's ID, zero among them, or is not one frame. |
| `tests/channel.rs` | In order, whole and once over loss, duplication and reordering, both ways and across the wrap of the numbers. The resend clock over the links of `crates/net-host/tests/channel.rs`'s model: each fragment once where nothing is lost, at most a tenth again over a link slower than the first delay, one that slows down and one that recovers. Each cap at both ends. A duplicate with other bytes, which changes nothing. A receipt for what was never sent, a receipt that was lost, a message taken late, one that is taken and so starts the stall's count over, an instant that goes backward, a peer that falls silent. One message over a socket. |
| `tests/hostile.rs` | The mutation harness, `attack`, which counts the bytes each parse asks for, freed or not (`TagStats::total_bytes`), in the test profile and in release: 400,000 changed inputs a parser from a seed, and in the nightly workflow a hundred times as many (`LACTOSE_HOSTILE_DATAGRAMS`) from a seed that is the run's number (`LACTOSE_HOSTILE_SEED`, printed on a failure), after every line of `tests/hostile_corpus.txt`, which holds each input a parser ever failed on, and after each valid input that one bit parts from a refusal which changes at random do not reach. One call for each parser: `UdpPacket::parse`, `parse_from_server`, `parse_from_client`, `parse_message`, `ClientMessage::parse`, `expand`. None panics; none asks for more than eleven bytes for each it was given and 128 for the substituted ticks, and `expand` for more than a message's cap; what one accepts encodes to the same bytes; and the second reader accepts the same datagrams above the transport, and the same messages, as the same values. The channel's two ends, beside models of what each holds, under fragments and receipts wrong in one field. |

Of `net-transport`'s part:

| Where | What |
|---|---|
| `tests/transports.rs` | Each transport under the conformance suite, with every refusal of a dial each can give: the loopback `Ordered`, UDP `Unordered`, `Impaired` over either `Unordered` with no loss and `Lossy` with it. Three wrong transports the suite catches. An end that leaves over a delay, heard at its peer. An impairment to the microsecond. Two runs of a seed over the impaired link alike. Over sockets: a silence timed out, a peer whose port is closed, the wait of a client that is over, and what a stranger is answered. |
| `src/transport/udp/tests.rs` | The handshake with no socket: nothing kept and nothing larger sent before a cookie returns; whose a cookie is; what a datagram without its token does; repeats; the caps, on what is live and on what ended, and the seat taken back; the hellos one poll answers; the order of one poll; a silence counted from the last datagram read; a payload over its bound, dropped at both ends; IDs that run out; a dial that gives up; what a client drops; two runs of a seed alike, every datagram of the handshake. |
| `src/transport/seats.rs` | The caps against a list of who holds what. |
| `src/transport/packet.rs` | No packet prints a nonce, a cookie, a token, a credential or a payload. |
| `src/transport/loopback.rs` | An end that is dropped, heard by a peer that is connected, that waits and that dials after; a full server's seat left to the next dial; the order of one poll. |
| `src/transport/impaired.rs` | Over a transport of the test's: the wait cut to what is held, no round trip, a loss that moves no delay, the order of one poll, a held end beside a new connection. |
| `src/transport/socket.rs` | What a wait of a millisecond lasts, printed; a datagram that ends one; the bound of a drain and the wait behind it; what a failed send is. |
| `src/thread/tests.rs` | The loop, over a half of the tests' own with a mailbox and a transport as the real ones have: a pump held open while a leave and a `stop` run, with the reason heard at the peer, over the loopback and over UDP; a flooded socket; the handle dropped against a running pump; a half that closes by itself; a panic; what the flag alone publishes, by `stop` and by drop; the thread's class; how long it waits. |

Of `net-pack`'s part:

| Where | What |
|---|---|
| `src/pack/tests/common.rs`, with `clumps.rs`, `departures.rs`, `readiness.rs` and `replication.rs` of `crates/net-host/tests` | That crate's scripts and seeded runs, unchanged, over the real packer, the wire's bytes and the quantiser in them, and the model's receiver over a client's two worlds with the hooks they ship with: `assert_converged` through joins, resyncs, regions that leave and return, entities that move and are destroyed while their regions load, and loss. No spawn is refused for a region whose load was pending, and no entity of a region that entered outside a full frame is named before its `ClientReady`. |
| `src/pack/tests/sessions.rs` | A second model, which shares with the first only what ships: one to four clients whose players walk from region to region, the packer run up to eight times a tick or not at all, late and refused documents, merged frames, clients that dial again, apply many frames in a step or report seldom. Fourteen seeds, and 400 by hand (ignored). |
| `src/pack/tests/runs.rs` | Runs of their own over the same: a channel that loses and documents that come late, a quarter of the budget, 200 seeds (ignored, by hand), and one script run twice with every byte compared. |
| `src/pack/tests/joins.rs` | The join budget: places in the order of asking; a place that makes no progress, one held to its limit, one whose frame the server never makes; delivered and not acknowledged is no place; the spacing; a gather's frame; the rate; no state datagram of a full frame's tick before it or after, though the packer runs twice at that tick with the request between. |
| `src/pack/tests/cuts.rs` | What waits behind a document and behind a frame, by its stamp; a document or an answer that comes too late; a `ClientReady` that comes too soon; what a later admission is told, of what was given before its first cut too; the regions that follow the player, each reported ready and unready. |
| `src/pack/tests/unfit.rs` | What does not fit: a frame cut again a region fewer, the player's own region alone the last time; a region's message; an entity over a datagram, before a frame, after it, grown to it and destroyed; the cap, whom it names first, and what is destroyed or leaves behind it; a refused document, and one refused before its region was the player's own; the channel's reserve, and a client whose reports come late, which keeps its own region and its connection. |
| `src/pack/tests/stream.rs` | The substituted ticks, over loss, reordering, silences and the least budget; only what changed, and nothing twice; claims between two frames and claims traded; a predicted spawn's origin; a move between two regions; the longest an entity waits at a tenth of the budget, and the most bytes a second; the most datagrams of one pack; what a client that acknowledges nothing is owed. |
| `src/pack/tests/updates.rs` | What an update holds, over a random stream on a link that loses and reorders: each datagram held, as it leaves, to the rows owed at the ticks it was made from, and the receiver's rows to the world's, behind it in the components left out alone and equal after a full frame. With nothing left out and a player with no transform, the bytes of the packer before D204, by digest; two runs of one stream, the same bytes. |
| `src/pack/tests/rates.rs` | The waits by distance, 256 entities round one player and more beside it, 4, 16, 20 and 40 within eight metres, with the packer's counts held to what was sent; the longest at a tenth of the budget with 4, 20 and 40 there; the distance at its two ends; a gain told until it is acknowledged and no longer; a player whose entity is gone, and one that never had a transform. |
| `src/server/tests.rs` | The three parts from one thread, at given instants: a join through all three; what lies behind the end of its connection; a seat traded while the new connection drops, with the packer's reading at each of five places and the drop known before the trade or after it; the first reason and only one; a mailbox at its cap; the most of one pump and the room for a reason in it; the instants a pump names, for a receipt, for a gap and for what waits; a connection that is over before it is reported; each way an end is over; and each order of two steps that the threads rest on, with the other part's step put between them. |
| `src/server/tests/threads.rs` | The first four of the thread's proofs over `ServerNetwork`, with `shutdown` and `stop` for the leave; a transport that knows no key; an idle half for a second, its pumps counted; the three parts on three threads over the loopback, with clients that join, resync, trade seats and drop. |

Of `net-input`'s part:

| Where | What |
|---|---|
| `src/input/tests/sender.rs` | What a datagram carries, over the wrap of the ticks and up to a gap; a clock that goes back; the round trip, once a datagram and less what the server held; the 256 datagrams remembered; a margin from before a jump, which is not told. |
| `src/input/tests/queue.rs` | A tick given its sample or a substitute; a client that begins late; a tick asked for out of order; a sample delivered again, with other bytes; a forged tick; what lies past the reach, up to the places there are and dropped for a clock that went back; the margin after a client that went back; and 32 seeds of datagrams of any tick, sequence and contents, each script run twice, beside a model that keeps the first sample of each tick to come within reach. |
| `src/client/tests.rs`, with `tests/script.rs` | Milestone 3's clock script and link, by its constants, over the real sender, queue, estimator and session, for its pair of seeds and 24 more: no snap and at most one substitute outside the stall's window, the stall's last substitute within sixty frames of its end, one resync; the received time within half a tick of the mean transit of the second before, forward from every frame to the next, and `server_tick` of it; the whole client stalled, and its frame loop alone; a run twice alike; the size and rate of the input datagrams. The same with a delay that steps to each of 225 others: late no longer than five seconds, and two snaps at the most. And by hand when each datagram leaves, a snap told once, and one that nobody took told again. |
| `src/client/tests/link.rs` | A client, its link and its server in continuous time: the two tables of "The clock" and their bounds, over two and four seeds; a join over any delay; how a frame tells a step of the received time. The ten minutes of the first are run by hand (ignored). |
| `src/client/tests/threads.rs` | The client's two halves on two threads: each sample taken once and in its order, each snap told once and its move heard. |
| `src/clock/tests.rs` | The estimator by hand: nothing before the first datagram; the smoothed round trip; a datagram out of order; the signs and bounds of the steering; datagrams that arrive together; a server that stalls, that catches up, whose ticks jump, go back and wrap; one drift one snap; the lead over a way back that changes; the margin aimed at by the datagrams sent; a time scale and a pause; and 32 seeds of anything at any instant, within the bounds and twice alike. |
| `src/server/tests/inputs.rs` | The samples through the network half and the session half: each to its player and tick, the packer told, a tick refused; a queue that begins with the admission, and at the first tick asked for; the events a tick finds, reported by the next poll; a tick's samples there before the packer hears of them; a server that catches up; a tick of an end that is over; each mailbox's cap alone; and a client's inputs the same whatever another sends. `src/server/tests/threads.rs` has them on three threads. |

`net-client` repeats two of the thread's over `ClientNetwork`: the first, and the half
that closes by itself, which is a client's usual end (refused, or the server left), with the
reason read by the session from a half that sits in the slot; and it adds the handle dropped
after a `leave`, with the reason heard at the server, and an idle half over the thread for a
second, with its pumps counted and bounded: whether the thread sleeps at all is the instant
the real `pump` returns, and one that is always due would burn a core with every other proof
green. What those halves do with their mailboxes is theirs, and the loop's part
is proved here. The panic and the wait need no repeat.

The nightly Miri job runs the crate under four seeds, its unit tests in one entry and its
integration tests in another. It leaves out each test that opens a socket,
`tests/hostile.rs`, whose allocator Miri runs only with Tree Borrows, the runs of the clock
script and of the link's model, which are arithmetic on one thread, and the bound on the
ended connections remembered, which takes a thousand dials; more are shorter there. Miri is
what sees the ordering of the thread's flag: natively no test does. The server end's tests
run there with the thread's, but for the two that answer a request for documents: that is
compressed, and zstd is a C library, for which the packer's tests are left out too.

Of the rest the facade owes only what compiles: the static assertions at the foot of
`src/lib.rs` (every type that changes threads is `Send`, the dialer and the schema are
`Sync`, and `NetworkHalf` admits the two network halves alone), and the nine sketches of
`tests/consumers.rs`. The rules of the packer and the receiver are proved now, over models,
in `crates/net-host/tests`, with the rules of this file's two fix rounds among them
(`tests/full_frames.rs`, `tests/channel.rs`); each lane above owes the proofs the plan's
table names for it, over what it builds, and these beside them:

- `net-client`: frames dropped unread asking once the session reads again and not
  before, with a gather's frame in between; no frame for a window held ten minutes and
  one when it is let go.
