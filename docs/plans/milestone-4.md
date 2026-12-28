# Milestone 4 plan: Network

Status: accepted, and applied by the merge that brought it to main, on `41d672de` (section 6),
after milestone 3 exited on 24 December 2026 (D197's addendum). This text is the third draft
(`9a88b68a`) with the owner's answers and rulings of 24 December 2026 filled in (section 9), the
pass of a project review of what milestone 4 builds on, and the answers to three reviews of that
pass. Decision 5.15 keeps the passes and what each moved. The last review, of `a10fff23`, asked
for changes of text alone and gave the texts. This text takes them, and the coordinator, no
reviewer, has read it since. It was checked against main at `2337c537`, architecture revision
3.5, which holds milestone 3's record (decision 5.12), at `2865c66c`, which holds the record of
the ruling on the M1's gate and the merge of lane `client-fold`, and at `41d672de`, where that
exit closed. The exit ruled nothing "not met", took no decision number and amended nothing of
the architecture, so it changed no text here. This plan maps each milestone 4 criterion of
architecture section 22, what sections 19 and 22.1 leave to milestone 4, and every
`docs/verification.md` row that gates milestone 4, to a lane, the coordinator or the owner. It
orders the lanes and takes the decisions that order needs. It carries architecture revision 3.6
and proposes two `docs/decisions-log.md` entries and the verification row text that goes with
them (section 6). Section 8 says what it could not verify. Section 9 holds the owner's answers,
and what the owner was told and did not rule on.

A sixth pass, on main at `852c65f9`, settles D203 a second time (decision 5.16). The fifth pass
rebuilt every world's solver at a period, and that lever fell to its review and to a trial. The
lever is now the order of a pair in the pinned Rapier, by a patch of sixteen lines that stands on a
ruling which is the owner's (section 9). Lane `solver-rebuild` becomes `pair-order`. The pass also
takes every correction `net-facade`'s four rounds asked of section 3 and what `net-transport` and
`net-api-m4` settled for the lanes after them (decision 5.17), and it says what criterion 3's
reading holds and what it does not (decision 5.4). The floor stays 192 runs. The pass was reviewed
once, against main at `d0c2d1cf`. The review found no fault in the lever and eight in the text, and
this text mends them. What the lever leaves was sized from a run of a form the decision rules out,
and told as a spacing where it comes in bursts. The rebuild's better counts on what is left were not
said. The case against the patch was thinner than an opponent's. The reading of criterion 3 is
looser than the criterion's words and was not called so. The swarm's rule did not keep criterion
1(c)'s 2 s. Two questions go to the owner where one did (section 9). A second review read the mended
text, found its numbers right and six faults in its words, and this text mends those too. The two
questions are put one after the other, in that review's words, which tell what the first ones left
out: the runs with a stall, the 23 runs the rebuild was read in, and that one walking pace was
tried. The rule of eight frames wanted at once now holds `net-32`'s whole client and `session`'s
script as it holds the bots (decision 5.2). Its texts for `docs/verification.md` and the
architecture are the coordinator's to apply and are not in section 6, which stays the record of what
the plan's own merge applied.

What the tree holds at `2337c537`, read from the code at `a8bf5bc4`. Between the two only lane
`metal-loss` changed code, in the Metal and Vulkan backends, `lactose-platform` and the client
binary's tests:

- **Exists.** `lactose-net-api`: the staged frame, the gather, the client's `StagedState` hook's
  types. `lactose-net-host`: the quantised wire values, `Handshake`, the `Transport` trait, packet
  sequences and the ack field, per-client interest and `SendBudget`, the interpolation buffer,
  `ClockEstimate`, the control messages. `lactose-predict`, `lactose-persist`. `lactose-app`'s
  `Server` and `Client`. `lactose-sim`'s `SessionEvent::{Join, Leave}` and its `Journal` types.
  The client and headless binaries. `game-sim`'s sketch and its walk.
- **Stand-ins.** The packer and the receiver are models in `crates/net-host/tests`, and the one
  `Transport` is a loopback sketch in a test. The milestone 1 spike, `crates/app/tests/spike.rs`,
  holds its own packer, input task, clock estimator and link, in one process. `Client` is the
  prediction world alone. `lactose-app` builds its predictor at `DEFAULT_DEPTH`, sixty, a
  placeholder. `PlayerId` is an identity "for one session". `Handshake`'s boundary build ID and
  cooked data hash have no producer.
- **Missing.** `crates/net` and `crates/app-server` do not exist, and no crate opens a socket. The
  journal has no byte form, no writer, no reader, no replay driver and no `services`. `Transport`
  has no conformance suite. There is no readiness hold, no `Server::forget`, no replicated world
  in `Client`, no player's character in `game-sim`, and no overload ladder.

Conventions:

- A verification row is cited by its line number in `docs/verification.md` at `2337c537` and by
  its opening words, since line numbers move. The record moved none: it changed rows where
  they stood and appended row 323.
- A name in code font such as `net-pack` is this plan's handle for a lane (section 3).
- Cost is counted in agent runs, as `docs/plans/milestone-3.md` counts it. An implementation lane
  is seven. `reviewer-gpu` or `reviewer-concurrency` beside the first review adds one. A third
  fix round this plan expects adds two. A small lane is five. A facade is six, and seven with a
  second reviewer. A spike that delivers a result file is seven. A planner's decision is three.
  The totals are a floor.
- "The M1" is the development Mac, an Apple M1 with four performance and four efficiency cores
  and 16 GiB. It is the only machine at hand: the owner said on 21 December 2026 that no Windows
  machine is available, and no date is known. "The laptop" and "the desktop" are the PCs of
  milestone 3's plan; neither reads anything here.
- "CI" is the hosted linux-x64, windows-x64 and macos-arm64 runners. By the coordinator's record
  on 24 December 2026, most macOS jobs of the pushes before that day were never given a runner.
  The run at milestone 3's measurement commit was given all fifteen of its jobs (row 323), so
  the shortage does not hold of every push, and this plan waits on no macOS runner either way.
- "The session" is the workload of decision 5.2, "the link" its injected latency and loss, and
  "the swarm" the thirty-two simulated clients of decision 5.1.
- "Not read, and carried to milestone N" is D197's wording for a criterion no machine at hand can
  read. Nothing so marked is called met.

## 1. The criteria

Section 22 gives milestone 4 three criteria. D153 places the networked client and the server
binary here. Decisions 5.1 to 5.5 say how each is read. Two of those readings were put to the
owner, who took the plan's on 24 December 2026 (section 9).

| # | Criterion | What proves it | Machine | File or run | Closed by |
|---|---|---|---|---|---|
| 1(a) | Thirty-two clients join and leave under injected latency and loss, each converged within 2 s, as ticks | A recorded test, `session`, in `lactose-app`'s integration target: the server and thirty-two client ends of `lactose-net`, each with a replicated world, in one process over the link, joining and leaving by a seeded script. The script keeps at most eight frames wanted and not yet delivered at once, resyncs among them, since a ninth would end past the 120 ticks (decision 5.2). Every join's full frame is staged, and applied by the client's replicated world, within 120 ticks of the tick that applied the join. At that step the client's replicated rows equal the server's rows of its relevance set at the frame's tick: passed through `lactose-net-host`'s quantiser where the wire quantises them, exact everywhere else (decision 5.2). The server's hash, each client's and a hash of every datagram are recorded under SOUR | CI's three platforms and the M1's merge gate, compared by architecture mode | The nightly's `sour` jobs, and the pull request's if its job holds its budget (decision 5.6) | `hold`, the last lane the test needs |
| 1(b) | The server tick under 16 ms | `net-32`: the server binary in release and the swarm in a second process, UDP over loopback, ten minutes. The tick's 99th percentile over all ticks is under 16 ms, and so is every tick that applies a join or a leave, the tick that cuts a join's documents counted as one of them (decision 5.17), with the one repeat decision 5.2 allows. The plan's own hold: the tick less its step under 9 ms at the 99th percentile (decision 5.2) | The M1, in its quiet window. On x86-64: not read, and carried to milestone 5 (decision 5.5) | `docs/results/net-32-apple-m1-<date>.md` | `swarm`, then the quiet window |
| 1(c) | Each joining client converged within 2 s, on its own clock | The same run: at least 128 joins, each timed from the bot's first datagram to its full frame decoded whole; the longest is under 2 s. A whole client's join, with its regions loaded from its pack and its full frame applied, is timed ten times in `net-solo` and once beside thirty-one bots, and held to the same. Its frame is one of the eight wanted at once, and the bots keep to seven beside it (decision 5.2) | The M1 | `net-32` and `net-solo` | `swarm`, `client-bin` |
| 2 | A recorded server session replayed on aarch64 hashes equal | The server binary's journal of a session with eight bots, 3,600 ticks, written on linux-x64 with the world hash of every tick, and replayed from its start on aarch64: equal at every tick. In process, `journal`'s recorded test replays one from its start and from a checkpoint taken with contacts live (row 116) | Recorded on CI's linux-x64 runner, which is an x86 recording (decision 5.3). Replayed on the hosted linux-arm64 runner nightly and on the M1 at the exit | The nightly's `session` jobs; the M1's replay of that run's artifact, its run id in the row | `journal`, `session-ci` |
| 3 | Solo traversal over static geometry at 100 ms round trip with 1% loss: fewer than one correction a minute | `net-solo`: the server binary and one whole client, both worlds, in two processes over the link, the player's character running `walkers`' cooked terrain around its twelve outer regions for ten minutes, across at least twelve borders. Fewer than ten corrections in each of three runs, for a kinematic character and for a dynamic capsule: a correction is a reconciliation that re-simulates, counted from the tick the join's full frame is applied, and a resync after the join counts as one whether or not it re-simulates (decision 5.4). A fourth run of each character asks for one resync after its first border and is held to the same, since a full frame applied past a border is where the capsule failed (decisions 5.4 and 5.16). `net-replay` holds the same traversals in one process, and each again with a resync at three places of the route, on the server's clock and under the spike's clock script, where only what the script's one stall caused is counted apart; its count is a function of its seeds, which decision 5.4 names. The route is run at 4 m/s. A walk at 1 m/s is static geometry too and is not held: `net-replay` records the capsule's, and the exit states it beside the criterion. That reading is looser than the criterion's words, so the best verdict open at the exit is "met as restated", and the restatement is the owner's (decisions 5.4 and 5.16, section 7) | The M1 for `net-solo`. The M1 and CI's x86 runners for `net-replay`'s count, which is no timing | `net-solo`, `net-replay`; `net-replay`'s short form is a recorded test | `pair-order`, `client-bin`, `predict-budget` |

| Delivered (section 22, and sections 19 and 22.1) | The proof it owes | Closed by |
|---|---|---|
| `net`, with its transports | `lactose-net-host`'s conformance suite passed by the UDP transport on the three CI platforms, which freezes `net-host` (section 20) | `net-facade`, `net-transport` |
| Interest management | A client is sent no entity outside its relevance set, and an entity that leaves the set is released within a bounded number of updates: tests of `lactose-net` against the models in `crates/net-host/tests` | `net-pack` |
| Bandwidth prioritisation | A client's bytes a second never pass its `SendBudget`, and under a budget a tenth of what its set needs every entity is still updated within a stated interval: read among sixty at 160 bytes a datagram, 254 ticks with four of them within 8 m of the player's own, 601 with twenty and 1,033 with forty. At the default budget and among a crowd of 256, an unclaimed entity within 8 m of the player's own is updated within the sampling delay of 6 ticks while at most sixteen stand there, and every 4 ticks while a few do; one within 32 m and any other are updated at the waits `net-rate` read with every entity of the crowd changing at every tick, 33 and 96 ticks on average with four within 8 m and 46 and 134 with sixteen (decision 5.18). With twenty within 8 m those there still keep the six ticks, 3.4% of their waits over it, and with forty they do not, at 8.9 on average | `net-pack`, `net-rate` |
| Reconciliation | Criterion 3, and the spike's four scenes re-based on `lactose-net` and read against the baseline file (row 164). The order of a pair in the solver, made a function of keys on both ends (decision 5.16). The claim policy is decided here and built at milestone 5 (decisions 5.11 and 5.16) | `pair-order`, `client-worlds`, `predict-budget`; `predict-claims` for the decision |
| Resync | A client cut off for five seconds, and one that reports an asset failure (section 14), each asks for a resync and converges within criterion 1's bound: recorded. A failure the server stamps reaches both of a client's worlds at its tick | `net-client`, `server-net`, `client-worlds` |
| Late join | Criterion 1 | `server-net`, `hold` |
| Client and server `app` | `lactose-app-server` runs the session on linux-x64 in CI on every pull request, in a short form. `lactose-app-client` joins it and draws both worlds on native Metal, in the M1's window tests | `server-bin`, `client-bin` |
| SOUR architecture mode on every PR | The `sour (architecture)` job on every push, with a linux-arm64 leg (decision 5.6) | `sour-arch` |
| The Haswell-masked run (section 8.3) | A nightly job whose baseline hashes equal linux-x64's | `session-ci` |
| Network drop, reconnect, disk full and corrupt save each have a defined path (section 19) | `ErrorPolicy::MILESTONE_4` in `lactose-app`, and one test for each path | `server-net`, `client-bin`, `save-paths` |
| Player profile portability between hosts (section 22.1) | Re-gated to milestone 5 (decision 5.11) | This plan |

## 2. The verification rows

Every row whose gate names 4 at `2337c537`, and one other this plan reads, row 164. Milestone
3's record changed three of them. Row 298 gained its gate at 4. Rows 137 and 288 are Done at 3 on
the M1, their laptop's readings went to 5, and each keeps a part at 4. Row 202 names 4 on a
condition that the owner's ruling on the M1's gate has since failed.

| Row | Opening words | Owner | What closes it |
|---|---|---|---|
| 44 | Directory fsync after a rename (D130) | `save-paths` | Milestone 4's part is done: the save path treats a failed directory sync as content in place with its durability unknown, says so in its log line, and a caller tells it from a save that is not in the slot, by a test through the pool's hook (`tests/proof/failed_save.rs`). The file systems still unmeasured stay open at 5 |
| 61 | Player portability between hosts | This plan | Re-gated to 5 (decisions 5.8 and 5.11) |
| 77 | Two section 5.2 and 9.7 features are not in the ECS facade | This plan | `decimate` re-gated to 5 with the ladder's climb (decision 5.11) |
| 85 | `lactose-sim` (D118) is implemented and reviewed | `session-ci` | The x86 reading of the hash's cost: a hosted runner's figure is recorded as a runner's, and the bare-metal one is carried to 5 |
| 90 | Float `%` inside the boundary | `sour-arch` | `clippy::modulo_arithmetic` and the two `disallowed-methods` in every boundary crate, held by `cargo xtask boundary`, with fixtures |
| 97 | `REDUNDANT_SAMPLES = 8` | `net-input` | The input packet's size after delta coding, against the client's upstream budget the facade states |
| 99 | `lactose-net-api` is implemented | `swarm` | The gather's span in `net-32`. The session's gather is small, so the iterator is decided at the game's weight: the decision is re-gated to 5 with the figure |
| 101 | `net`'s packer must send a claimed spawn whole | `net-pack` | A test in which the frame of the input tick carries the spawn whole |
| 102 | Region resources mutated after relevance | This plan | Re-gated to 5: decided before a game predicts an owner's despawn or region move, as the row says |
| 104 | The client's replicated world steps once per server tick | `client-worlds`, `hold` | The catch-up after a stall is measured against the frame and decided, and the replicated world's catch-up loop folds before every step, as `Client::frame` does since lane `client-fold`; readiness is a field of `TickInput` keyed by player and region, journaled (decision 5.9) |
| 109 | The boundary build ID hashes every vendored directory | `journal`, `server-net` | `lactose-app` computes the ID (`journal`), and the handshake's value is made with it (`server-net`); a test prints it and architecture mode holds it equal on every platform |
| 111 | `cargo xtask vendor`'s structural scan | `sour-arch` | The unit cases, since that lane is the one in `tools/xtask/src` |
| 112 | The reconciliation tolerance (D124) | `predict-budget` | The defaults re-set from `net-replay`'s `absorbed` figures. The doubling is re-gated to 5 with the sleep-state rule's build (decision 5.11) |
| 113 | Solver history departure in the prediction world | `predict-claims`, `pair-order` | The trigger named by the spike and the lever by D203 (decision 5.16): the order of a pair, built by `pair-order`, with the solver colours given back in the adapter. What the lever leaves, a slow walk, a join pressed along a static, pushed crates and two gaps of the form, is a new row at 5. Thrown sets that overlap stay at 5, with the claim policy's build |
| 114 | A claimed body's sleep state | `predict-claims` | The rule, by D203 (decision 5.16): the server puts the body back at the claim, and no activation state travels. The build is re-gated to 5 with the claim policy's, and reads the rule's figures again under the pair order first |
| 116 | The journal checkpoint's physics snapshot (D124) | `journal` | `Journal::services`, the snapshot's byte form, and the replay test |
| 120 | Whole-component records against a field-level diff (D129) | `net-facade`, `net-pack` | The relevance message's size on the session and the full frame's, as they stand, with the repeat of decision 5.2, compressed, and compressed with the repeat, read by `net-facade`'s probe; the compressed form is the wire's, and the repeat is built only if it takes a tenth off it; `net-pack`'s first figure reads that form under the link |
| 129 | Windows pack reads (D130) | The coordinator | Read at a PC's first session if one is at hand before the exit; otherwise not read, and carried to 5 |
| 133 | The store's frame-entry rule | `client-worlds` | Read again where `lactose-net` drives relevance, by test |
| 136 | `Server::relevance` on a background task | `server-net` | The task (`server-net`); the resync's reason in `ClientOutput` (`client-worlds`); `Server::forget` re-gated with its own row |
| 137 | SILO's load call against section 5.1's 0.5 ms slice | `hold`, `client-bin` | The part at 4 is a region's collision over 1 MiB, or a file in which a region arrives late for the player. A region that arrives late holds the player at the border, by test, and `net-solo` counts the holds its lap meets, which is that file. The record's longest call is 24.2 ms, and a region is asked for one region's side ahead, 32 s at the route's pace, so none is expected after the join; one reopens the decode, as the row says. The 1 MiB half stays with the cook, which refuses over it (D194) |
| 141 | Mount cost (D136) | `session-ci` | Linux: the server binary's mount beside its stepping world on the hosted runner, a runner's figure. Windows: not read, and carried to 5 |
| 146 | The lookup path's linearisation point (D136) | `session-ci` | As row 85 |
| 147 | The Haswell-masked linux-x64 run of architecture mode | `session-ci` | The nightly job, its cost and its first comparison |
| 148 | A prediction world holds at most 64 fixed colliders | `predict-budget` | The quiet reading of a slot's take over a bound collision, and the count of awake bodies |
| 156 | `lactose-net-host` ships no conformance suite | `net-facade`, `net-transport` | The suite, and the UDP transport's run of it |
| 157 | A region the server holds `Frozen` with its table published | `net-facade`, `net-api-m4` | The mode variant, decided in the facade and built before the packer |
| 159 | Transient presence on the wire (D141) | `net-pack` | The statement kept, its size and the gather's reads at a region load |
| 160 | Binds across a save (D142) | `save-paths` | Done: part (2) with the corrupt-save path, a damaged section's binds stand (D201's addendum); part (3) decided by D201, built with its caller, in the row that holds `Server::forget` |
| 163 | The slot's record (D143) | `predict-budget` | Decided where the ring's depth is sized |
| 164 | The netcode spike's baseline is result file `spike-net` | `pair-order`, `client-worlds` | Read, not closed. The pair order changes what the spike's eight replays count: `pair-order` reports the counts, and the file is written again in the first quiet window after its merge. `net-replay`'s eight re-based replays are compared with that file |
| 169 | The frame re-simulation budget has no figure | `predict-budget` | The budget, its statistic, the derived depth and the ring's memory (decision 5.13) |
| 192 | A pass system leaves the world hash as it found it (D152) | `net-api-m4` | The gather's half of the test |
| 198 | `lactose-net-api`'s `GatherState` is inserted | `net-api-m4` | The crate-private newtype, its accessor and the registration test |
| 202 | Device-lost recovery (architecture section 19) | This plan | The row names 4 only if MoltenVK stays in the M1's gate, and by the owner's ruling of 24 December 2026 it leaves. No lane is built. The loss of a `VkDevice` goes to 5 by the row's own words, and section 6 replaces the gate cell (decision 5.12) |
| 204 | The prediction world's copy of the local player | `client-worlds`, `client-bin` | The shadowing for extract and the slot table, by test and in the window test |
| 205 | `cargo xtask boundary`'s check of what a world registers | `net-facade`, `net-api-m4` | Where the client's `impl StagedState` sits, decided in the facade: the replicated world's hook is a shipped type, which `net-api-m4` builds (decision 5.17) |
| 232 | A frame that waits, for a region | This plan | Re-gated to 5: no shown server with clients is built (decision 5.11) |
| 288 | A step of the store is setup and teardown | `server-regions` | Stated by arithmetic (row 288); no content of this plan holds such a region. The part at 4 is a region whose own rows pass a frame. A load that enters over several steps is decided from that lane's measure, beside the record's 200 ms to apply a region of 100,000 rows and 39 ms to let it go. This plan's worlds hold regions of a few hundred rows, where the row puts a frame at about 4,300 |
| 289 | `AssetResidency::pinned` builds a hold's table | `session-ci` | As row 85 |
| 292 | A hold is on an `AssetSet` and follows the current version | `table-hold` | Whether `AssetResidency` gains a hold on an exact `VersionTable`, decided by the first caller |
| 298 | A light bin's overflow has no counter | `bin-report` | The renderer's report of the bins a frame listed more than 31 lights in, beside the cull's, which D194 asks of this plan (decision 5.12) |
| 302 | A streamed region's bodies leave the solver | `predict-budget` | Section 15.5's fourth test for one region, in the traversal |
| 317 | What outlives a region under no budget (D194) | `server-regions` | Read on a ten-minute server with thirty-two anchors: nothing grows with the ticks. The records are bounded by the layout's regions and by 84 bytes for each join there has been, so the row stays open for `net-scene`, whose applier decides what of a player stays after a leave |
| 318 | The host budget against what is no region's (D194) | `server-regions` | The server's share, 8 MiB of `Asset`, one anchor's |
| 319 | The regions budget for more than one anchor (D194) | `server-regions` | The server's two numbers: 144 regions, the whole of `field-500k`'s grid, and one a step |
| 321 | The step in which regions leave, and a step on a device (D194) | `server-regions`, `region-release` | Closed for a server: a tick lets go of one region at most (decision 5.10, D194). A step on a device stays with the row |

Row 100, `lactose-predict` is implemented, is Done, and its text leaves milestone 4 one choice:
whether the correction that follows a join or a resync is accepted, or the client re-simulates
from the frame's tick. Decision 5.4 accepts and counts it, and `client-worlds` reads the count.
The visual blend of a correction, which `crates/presentation/README.md` leaves to milestone 4,
is `client-bin`'s. Two things the READMEs leave to milestone 4 are in no row. A failure the
server stamps reaches a client through `TickInput::failures` (`crates/sim/README.md`):
`net-facade` shapes its message and `StagedFrame`'s field, and `net-api-m4`, `net-pack`,
`net-client` and `client-worlds` build it. Whether a client's two worlds share one solver pool
(`crates/app/README.md`) is `session-design`'s to decide and `client-worlds`' to build.

Nine rows are new since the plan's merge and have no line number here. D200 adds two: a hook's step
that pops several frames, which `net-api-m4` closes in both hooks, and what a platform keeps of the
network thread's wait. `net-transport` merged with each platform's wait chosen, and the row's open
part is Linux's and Windows' figures, which the coordinator reads from CI's log after the push
(decision 5.17). D203 adds two. What the pair order leaves, a slow walk, a join pressed along a
static, pushed crates and the two gaps of the form, is gated at 5 and owned by no lane of this plan.
How far a correction moves a character, and how close together corrections come, is gated at 4:
`client-worlds` records each correction's tick and jump in `net-replay`, and `client-bin` sizes its
blend for a burst of them (decision 5.16). D204 adds five. Two are gated at 4. The wait between
two updates of an unclaimed entity, by distance, with the share of frames a near one is
interpolated in: `net-rate` holds its bounds on a made scene, and `swarm` and `client-bin` read
it in the session. A remote character's pose in the state and at the phase its sample names:
`remote-pose` and `net-client` hold it, and `client-bin` shows it (decision 5.18). The other
three are gated at 5 and owned by no lane of this plan: a sparse entity that stands and jumps, a
claimed entity sent whole, and what the packer's list and weights leave.

## 3. The lanes

Two tracks run side by side, since two builders at a time fit the M1's disk. A track holds one
building agent at a time, a lane or its reviewer. Design is Fable and a lane is Opus. Review round
1 is `reviewer`, with the second reviewer the table names. "The parsers' second reader" is a
second `reviewer` briefed as decision 5.8 says, and adds one run as any second reviewer does.

**Track N: the network, then the binaries.**

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `net-facade` | `architect`. `lactose-net`'s facade: the server end and the client end, the network thread and its staging queues, a client end its caller drives with no thread of its own, the packer and the receiver, the reliable ordered channel, whose server end compresses a message before it fragments it, and its named caps, the input queue and its jitter window, the clock estimator, the UDP, loopback and impaired transports, the source of randomness as a parameter. In `lactose-net-host`: the `Transport` conformance suite, the byte form of every wire type, the handshake of decision 5.8 behind `Transport`, `JoinAccepted`'s entity, the message for a failure the server stamps, the full frame's form, fixed from a probe of one join's documents and spawns (decision 5.2), the interpolation of a phase. Three rules the project review found open (decision 5.15). A region opens to a client's packer at that client's `ClientReady`: outside a full frame, no entity of a region is named to a client before it has acknowledged the region's current relevance. A full frame's regions open with the frame, since a client applies nothing of a full frame before its regions have answered, and the server keeps no frame back for a client's load (decision 5.2). The receiver's rule, `JoinAccepted`, `ResyncRequest` and `StagedFrame::full` stand as merged, and a join needs no new type. Restated to it: in `crates/net-host/README.md`, the rule on what opens a region, the full frame's regions that count as delivered, the bullet on `ready`, what the channel's report of a delivery is for, "Moves", the tombstone and the bullet on what does not converge; `ClientReady`'s doc; the model's `delivered`, `relevance`, load and `CookedChurn::reaches`; `crates/net-api/README.md`'s sentence on a lost spawn. `ClientInterest::ready` is the crate's to keep, as `RegionInterest::is_ready` by D200, and is a second set beside what is open: a full frame opens its regions and readies none, a region leaves `ready` when it leaves `regions`, `resync` clears it, a `ClientReady` counts only for a region in `regions`, and it echoes the stamp tick of the `RegionRelevance` it answers, which for a full frame's region is the frame's tick. A missing slot stays the statement of a claim, so the facade names the most entities a server names to one client at once, a receiver's buffer holds that many slots, and a spawn that gets no slot ends the connection and is never staged. Two more are of that pass's review. A client holds a place in the join budget from its frame's request to the channel's report of the frame's delivery, and for no client's load; the drafts before decision 5.17 counted it from the frame's first fragment. The message that ends a connection says why: a seat taken by another connection, or a join ended (decisions 5.8 and 5.15). One more is of the review after that (decision 5.2). What leaves a region before it opens is kept: for each client and each region sent and not open, the keys of the entities its document placed that have left it since. None of them is named to that client. At the opening, or at the delivery of the region's leave, each that no other set holds is sent whole beside its move, or leaves with a tombstone that names its key, since the client holds no handle for it. A tombstone names the key as well for an entity whose whole send is not yet acknowledged. The set ends at the opening, at the delivery of the region's leave, at a full frame and with the connection, and an acknowledgement of an earlier stamp opens nothing. Decides rows 157 and 205, and the open half of row 120. With `reviewer-concurrency`; a third round expected | Nothing | Rows 156, 157, 205; the suite compiles against the loopback sketch; the three things decision 5.7 owes a later backend; in `crates/net-host/tests`, a model client that loads before it acknowledges: its store answers `Pending` for a seeded number of ticks, it holds a full frame until the frame's regions are loaded, and it acknowledges a region only once loaded. Over joins, resyncs and regions that leave and return, `assert_converged` holds, no spawn is refused for a region whose load was pending, the model packer names no entity of a region that entered outside a full frame before its `ClientReady`, a region that leaves and returns is not ready until it is acknowledged again, and an acknowledgement of an earlier relevance or of a region outside the set changes nothing. The model's load places what a region's document held, and entities are destroyed, and moved to open and unopened regions, between a region's document and the acknowledgement of their whole sends: `assert_converged` holds and no load is refused, a load refused for an entity the client still holds elsewhere counted apart, by its two orders. The probe's four sizes of the session's full frame, in the decision text | 9 |
| `net-transport` | The UDP transport over the standard library's socket, the loopback pair, the impaired wrapper that delays and drops by a seed, the handshake of decision 5.8 (the padded first datagram, the cookie, the connection token, the caps, which count keys), the network thread, and `Impaired::disconnect`, which hands on what it holds (decision 5.17). With `reviewer-concurrency` and the parsers' second reader | `net-facade` | The suite passes on three platforms, each link under what it says it keeps, UDP and the impaired wrapper as `Unordered` or `Lossy` and the loopback as `Ordered`, and the transports written wrong in the facade's tests still fail it (decision 5.17); before the cookie returns a server keeps no state and sends nothing larger than it was sent; a datagram without its connection's token changes nothing; no input makes the handshake's parser panic; the network thread's stop, raced against its pump and against the handle's drop on threads, with a Miri entry in the nightly (decision 5.17); what Linux and Windows keep of a wait of a millisecond, read from CI's log, and each platform's wait chosen from it (D200's row on the wait); `net-host` freezes | 9 |
| `net-wire` | The byte encodings and their round trips, the reliable channel with fragmentation and delivery acks under its named caps, each message of the server's compressed before it is fragmented (decision 5.2), the seeded mutation harness of decision 5.8 and the corpus CI replays. `TagStats` in `lactose-core` gains the bytes a tag has asked for in all, a crossing of one file, so that the harness bounds the room a parse takes and not only its count of allocations (decision 5.17). With the parsers' second reader | `net-transport`, `net-api-m4` | Every type round-trips; no input makes a parser panic, in the test profile or in release, read past its datagram or allocate beyond a named cap; a golden message that aarch64 and x86-64 compress to the same bytes; a message that would expand past its cap is refused before it is expanded, and a server expands nothing a client sent; the channel's sender over a link slower than its first delay, over one that slows down and over one that recovers, each fragment sent at most a tenth more than once; its tests over a socket send one peer at most 32 full datagrams before that peer polls (decision 5.17) | 8 |
| `net-pack` | The server's sender: relevance sets, the priority accumulator, the per-client mirror, delta coding against the acknowledged tick, a claimed entity whole, the claims and the keys of predicted spawns read from the gathered frame and given to the interest (decision 5.17), the full frame of a join, a resync or a full gather in the form `net-facade` fixed, under its join budget, with a fate for what does not fit, a `Mode` or an `Assets` change sent behind its region's document, at most 32 full datagrams for one peer in one pump, a stamped failure, a region's relevance with its overlay whole and no digest, outside a full frame a region's entities named to a client only from its `ClientReady` on, the set of what left a region before it opened, with each entity's move or tombstone at the opening or at the delivery of the region's leave, a tombstone by key for an entity whose whole send is not yet acknowledged, a place in the join budget counted from the request of the frame's cut and given in the order of asking, a connection ended whose place makes no progress, a place given back at its limit with the connection kept, and a connection's requests spaced (decision 5.17), and no more entities named to one client at once than the cap `net-facade` names (decision 5.15). Its first figure is the session's full frame, in bytes and in ticks from the join to its last fragment, alone and with eight joining at once (decision 5.2). With `reviewer-concurrency`; a third round expected | `net-wire`, `net-api-m4` | Interest management and prioritisation of section 1; rows 101, 120, 159; the models' `assert_converged`, with the quantiser, over the real packer; `net-facade`'s model client that loads before it acknowledges, over the real packer, through joins, resyncs and regions that leave and return: converged, no spawn refused for a region whose load was pending, and no entity of a region that entered outside a full frame named before its `ClientReady`; entities destroyed, and moved to open and unopened regions, between a region's document and the acknowledgement of their whole sends, over the model whose load places them: `assert_converged` holds and no load is refused, a load refused for an entity the client still holds elsewhere counted apart, by its two orders; four clients whose frames are delivered and whose regions are not yet acknowledged hold no place in the join budget; a claim made between two frames reaches its claimant's next frame whole, and a predicted spawn is matched by the key it was predicted under; the join budget's seven proofs and the five of what does not fit, as decision 5.17 lists them; a `Mode` or an `Assets` change never sent before its region's document; at most 32 full datagrams for one peer in one pump; the server end's three parts on three threads over the loopback, a `Ready` behind a `Disconnected` and a seat traded while the new connection drops among their interleavings, with a Miri entry in the nightly (decision 5.17) | 10 |
| `net-rate` | `lactose-net`'s packer after `net-pack` (D204, decision 5.18). `PackerConfig` names the components an unclaimed entity's updates leave out: a row of one is sent in a whole send and when the entity gains the component, and a change of its value is not sent and makes no entity due. An unclaimed entity within 8 m of the player's own entity weighs 128 and one within 32 m 12, by the translations the mirror holds, the player's last one kept when its entity is gone; the region's weights, the claimed weight and a tombstone's stay. `PackerCounters` gains, for the claimed entity, the two distances and the rest, the sends and the count of waits of 2, 4, 6, 8 and more ticks between two sends of one entity to one client, a wait counted where both sends fell at one distance, and within 8 m those that ended while more than sixteen entities stood there counted apart. In `lactose-net-host`, which is frozen, text alone, the rule for what a packet carries and the sampling delay, and new seeds where a seeded script of its tests asserts coverage the new order does not give. No byte of the wire. Small | `net-pack` | With nothing named and no transform for the player's entity, the packer's datagrams are `net-pack`'s byte for byte and no test of `pack` changes; the seeded scripts of `crates/net-host/tests` converge on every seed the lane runs, sixty at the least, as built and with metres weighed, and the seeds a script keeps are chosen so that its assertions of coverage hold under both; under loss and reordering no state datagram holds a named row of an unclaimed entity that had the component at its acknowledged tick, while a spawn, a full frame, the whole send after a move and after a change of claim, and a claimed entity's send hold it, a gain is sent in each update until the client acknowledges one sent since it, and a removal is sent; an entity whose only change is a named row is in no datagram; the receiver's rows equal the server's but for the named ones, which hold what the last staged datagram that carried them held, and in all after a full frame; over 256 entities on a grid of 6 m with a claimed entity of about 600 bytes among them, a mean wait within 8 m of at most 4.5 ticks, at most 5% of those waits over 4 and none over 8, the longest within 32 m 60, beyond 180, the claimed entity's 16, and with sixteen more entities within 8 m at most 5% of the waits there over 6; a player whose entity is gone weighed from its last translation; under a tenth of the budget with the player's entity among the set, every entity updated within a stated interval; the distance compared without a library call and two runs of one stream equal byte for byte; the reading over `walkers` kept, with its bytes by component and the wait between a walker's transforms | 5 |
| `net-client` | The client's receiver: decode to `StagedFrame`, a stamped failure among it, the inbox, the resync request, the interpolation buffer's writer, which pushes a state too for a row of the phase's component that arrives with no transform, with the transform as last received (decision 5.18), with the buffer sized from the cap `net-facade` names and a spawn that gets no slot never staged as a claim (decision 5.15). With `reviewer-concurrency` | `net-wire`, `net-api-m4` | The receiver against the model packer; resync of section 1; a test that fills the buffer, in which no claim is made and the connection ends; frames dropped unread ask for a frame once the session reads again and not before; two of the network thread's proofs over `ClientNetwork`, the pump held open and the half that closes by itself, the handle dropped after a `leave` with the reason heard at the server, and an idle half's pumps counted for a second (decision 5.17) | 8 |
| `net-input` | Both ends of input: the packet of eight samples, the server's per-client queue, the jitter window, substitution, the client's clock estimator, which also lends a frame the server time of the states then arriving as a mean over their transits, `received_time` (decision 5.18), and the spike's clock script as a fixture of its own tests, by the spike's constants. With `reviewer-concurrency` | `net-wire` | Row 97; an input reaches the tick it names or is substituted, never applied twice; over the clock script and the link, for the spike's pair of seeds and for link seed n with clock seed n, n from 1 to 24: outside the stall's window no input is substituted and the clock does not snap, the last input substituted for the stall falls within sixty frames of the stall's end, and the stall costs one resync at the most (decision 5.4); outside that window the transit `received_time` implies, `now` in ticks less its answer, is within half a tick of the mean transit of the datagrams of the second before, its answer never goes back from one frame to the next at sixty frames a second and steps only where the estimate says `snap`, and `server_tick` is it plus half `round_trip()`, rounded (decision 5.18) | 8 |
| `server-net` | `lactose-app`'s `Server` over `lactose-net`: the staged buffer handed to the packer, relevance on a background task, one task at a time for a frame's documents, which yields between two (D201), a region's document cut at the tick its `Relevant` is stamped with and shared only between clients of that stamp (decision 5.2), joins, leaves, timeouts, the handshake's three values and the line `serve` logs of them, the join cap, the network-drop path, and two things `Server`'s configuration names for decision 5.18: the components an unclaimed entity's updates leave out, which the packer is given, and the wire's form with its phase, whose two offsets are read from the registry by field. The packer checks no key of the first, so `Server` refuses, where it builds the packer's configuration from its registry, a key the registry does not have and the key of the form's transform, which would stop the movement of every unclaimed entity, with a test of each refusal. The packer weighs by metres only from a `Transform` on the entity its `Admit` names, so that entity is the player's character and has one. In a recorded run it calls the packer's task at a fixed point of its frame and hands each region's document over a fixed number of ticks after its cut, waiting for the work if it is not done, so that what a client is sent is a function of the recording; and it passes the packer nothing of claims or of predicted spawns' keys, which the packer reads from the gathered frame; and it records the tick `cut` returns as a tick that applies a join (decision 5.17). A player key names a seat while the server holds it: a timeout is a `Leave` in the next frame, and a connection that presents the key of a held seat takes its `PlayerId` and its character with no session event in the tick. The old connection ends in that moment, with its input queue, clock, handles and interest, without a `Leave` and with no timeout to come, and its client is told why; the new one is answered as a join is, and the player's readiness is withdrawn through the frame (decision 5.8). A join held in a region whose load ended is ended by a `Leave` in the next frame and its client told why, and the driver gains a query of a request's state, so that a later join into such a region is ended too (decision 5.15). With `reviewer-concurrency` | `net-pack`, `net-rate`, `net-input`, `session-design`; `server-regions` merged | Rows 109, 136; a leave returns every table to its size; a reconnect inside the timeout keeps its character, which still stands once the old connection's timeout has passed, and one after the timeout joins as a new player; of two clients that present one key the later holds the seat and the earlier is told; a join into a region whose set names an asset no pack holds is ended and its client told, and once a pack that holds it is mounted a second join loads the region; a recorded session whose packer's task and documents are made on other threads sends the same datagrams under SOUR's workers mode, which criterion 1(a)'s hash of every datagram rests on | 8 |
| `server-bin` | `lactose-app-server`: the binary, its deployment parameters (the join cap, the cap for one address, which also sets how many of an address's ended connections are remembered, the address it is bound to, the send budget, the join budget and how many clients hold it at once, the region policy), the journal on and no save written, so that its next start is a new world (decision 5.8), the `replay` argument and `cargo xtask session replay` (D201), the foreground task role taken and printed, its place in `crate-tiers.toml` and `[feature_roots]`, a short session on every pull request | `server-net`, `journal` | The binary runs the session's short form on linux-x64 in CI; the denylist holds; the transport's counters printed at its stop, the hellos left unanswered among them, the packer's waits by distance beside them (decision 5.18), and one line when the connection IDs run out (decision 5.17) | 7 |
| `client-worlds` | `Client` holds the replicated world beside the prediction world, built by `build_client` from the hook, with the solver pool `session-design` decides; streaming in a client world from the tables it is sent; a failure the server stamped, fed from `StagedFrame::failures` to both worlds' `TickInput::failures` in the frame the receiver staged it with, which is its tick's when the message had arrived by then, and the replicated world's hook given its reporter, if the hook still takes one (decision 5.17); the spike's four scenes re-based on `lactose-net`, with the spike's own packer, input task, estimator and link deleted and its scripted claim systems kept in the test; the count of corrections, by cause, a resync after the join counted as one, for each correction its tick and the distance the character's present position jumps, so that a burst of them is read as one, and for each resync the ticks the character stood and the distance it was set back, at the join budget's delay (decision 5.4); the lists `pair-order` committed, re-based with the scenes and each count recorded again (decision 5.16). Two rules of the fold (decision 5.15): the replicated world's catch-up loop folds before every step, as lane `client-fold` mended the prediction world's on main, and `Client` keeps a `Relevant` or `Assets` change whose lookup answers `Pending` and folds it at the first step whose lookup answers `Ready`, unless a later `Irrelevant` or a full frame cancels it; a kept `Relevant` takes with it every later `Assets` and `Mode` change of its region, folded behind it in their order (decision 5.17). And the hold of decision 5.2: `Client` keeps a full frame, and the frames staged behind it, out of both inboxes until each region the frame names has answered, loads them from those answers, acknowledges each once it is in both worlds, and asks for a resync once for a region that failed, whether by its lookup, the limit, its bundle or a world's sync point, on a count kept by region across the resync. That request comes after the admission's frame and is not delayed, and a client that asks twice within five seconds waits the second time (decision 5.17). A load refused for an entity the client still holds elsewhere asks for its resync and is counted as any refusal is (D201). A region left out by the limit asks once more when its lookup answers, a full frame staged behind a held one replaces it, and a `JoinAccepted` empties the hold. And what D201 gives the lane: a region's tries by the table of `crates/app/README.md`, *A region's content*: a document try of two holds and an `Assets` try of one, after lane `table-hold`; the port of `crates/app/tests/content.rs` over the real client, its scripts and checks kept, as a unit test under `src/`; the resync's reason in `ClientOutput`; the wait behind a full frame for the prediction world's inbox, the request a refusal by the prediction world owes it at a region's second failure, and the longest wait of a release and the most tries waiting, logged or counted. With `reviewer-concurrency`; a third round expected | `net-client`, `net-input`, `session-design`; `predict-claims`' spike and `pair-order` merged | Rows 104 (catch-up), 133, 164, 204; `net-replay`'s eight replays; a stamped failure applied by both worlds with no correction; a frame whose `Irrelevant` is due at the second tick of a two-tick client frame unloads its region in the replicated world; over a store with nothing resident, a `Relevant` loads its region in both worlds, and a join and a resync each converge, the hold's length recorded; a client whose store fails one region is sent two full frames and no third, and plays without the region, and the same for a region whose overlay is refused at the sync point; a region whose load is refused twice for an entity the client still holds elsewhere, with a full frame that loaded it and its acknowledgement between the two, is not out (D201); a hold that reaches its limit ends, and a region it left out loads by one more resync when its store answers; `Stop` at a second failure of the player's own region, saying whether a failure or the limit ended it; a second full frame staged during a hold replaces the first; a `Mode` and an `Assets` change staged behind a `Relevant` whose lookup is pending are applied after it, in their order; each resync, the ticks the character stood and its set-back, and each correction's tick and jump, recorded in `net-replay`; the second request of a client whose store fails one region not delayed, and the wait of one that asks twice within five seconds recorded apart from a resync's stand | 10 |
| `hold` | The readiness hold: `TickInput`'s readiness field applied in `lactose-sim`, keyed by player and region (decision 5.9); the server's hold at a border, by the clamp `net-scene` builds for a region the server has not loaded; the client's acknowledgement once its region is loaded. The world's readiness follows `ClientInterest::ready`'s rule through the frame: the server withdraws a region when it leaves that client's relevance, at a resync, and when a new connection takes the player's seat (decisions 5.8 and 5.15) | `server-net`, `client-worlds`, `net-scene` | Criterion 1(a)'s `session`, whose seeded script keeps at most eight frames wanted and not yet delivered at once (decision 5.2), and which counts each load refused for an entity the client still holds elsewhere, by its two orders (decision 5.2); rows 104 (hold), 137; a recorded test in which a region leaves a client's relevance and returns, and its player is held at the border until the client acknowledges it again; a `Leave` and a readiness entry for one player in one tick, after which the player is gone and the world holds no readiness of it; a player whose seat a new connection took stands where it is until that connection's client acknowledges | 7 |
| `client-bin` | `lactose-app-client` connects: the network thread, both worlds through one render side, remote entities from the interpolation buffer, sampled six ticks behind `ClientSession::received_time` at the frame's instant, which is the estimate's server time less half its round trip, a remote character posed in the state and at the phase its sample names, by `remote-pose`'s surface, and the share of its remote characters interpolated, held and missed printed (decision 5.18), the blend of a correction, sized for a burst of corrections a tick or two apart and not for one alone, against the jumps, their spacing and the set-backs `net-replay` records (decisions 5.4 and 5.16), a reconnect after a drop and none after its seat was taken (decision 5.8), and a connect refused for its address told to the player apart from a full server (decision 5.17). `net-solo`, with its fourth run of each character, which asks for a resync after the first border, its count of corrections by cause, its count of the holds a lap meets and its record of each resync, the ticks the character stood and its set-back (decision 5.4), and the whole client that joins beside thirty-one bots (decision 5.1). With `reviewer-gpu` | `client-worlds`, `hold`, `remote-pose`; `swarm` merged | Client `app` of section 1; rows 137 (the count), 204; the reconnect path | 8 |
| `predict-budget` | The ring's depth from the re-simulation budget, the slot's record, prediction over a bound collision, the tolerance's defaults, the traversals in `net-replay`, each character's as it joins and with a resync at three places of the route, the capsule's walk at 1 m/s, recorded and held to nothing, and the twenty-four seed pairs under the script, each held to fewer than ten mismatches (decision 5.4), and `measure.yml`'s legs that read their count on linux-x64 and windows-x64, a workflow change pushed alone | `client-bin`, `net-scene`, `session-ci` | Criterion 3; rows 112 (the defaults), 148, 163, 169, 302 | 7 |

**Track S: CI, the session's pieces, and what waits on nothing of the network.**

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `sour-arch` | Architecture mode on every pull request with its linux-arm64 leg, a push to main whose `sour` legs the next push does not cancel (decision 5.6), `aarch64-unknown-linux-gnu` among `deny.toml`'s graph targets, the float `%` lint, the unit cases of `cargo xtask vendor`'s scan. A workflow change, pushed alone | Nothing | Rows 90, 111; the job's time on each leg; the linux-arm64 leg's first run; `cargo deny check` over the new target | 7 |
| `net-api-m4` | `lactose-net-api`: `RegionChange`'s mode variant and `RegionRelevance`'s stamp and mode, `GatherState` under a private newtype, the gather in a `SystemSet`, the gather's half of the pass test, `StagedFrame`'s field for the failures the server stamped, `StagingFrame`'s claims and binds, filled by the gather, which reads `ClaimedBy` itself, and kept by `merge`, the fold's text for modes, and the replicated world's hook as a shipped type (row 205). And D200's rule for a step that pops several frames: a hook pops every due frame before it applies any, and leaves out an entry that a later frame of the step unmakes. The rule is one function over a step's frames, which the replicated world's hook and `crates/predict/src/hook.rs` both call, so the lane crosses `lactose-predict` for that file (decision 5.17) | `net-facade` | Rows 157, 192, 198, 205's type, and D200's row on the hook; over each hook, a full frame, its region's leave and the region's return from a newer document leave the same rows whether they are due in three steps or in one; `net-host`'s model departures over both hooks; a re-simulated step leaves out what its first run left out; a claim written over another, stated to the packer at that gather | 7 |
| `session-design` | `architect`. What `lactose-app` and `lactose-sim` gain: the journal's byte form, its writer, reader and replay driver, `Journal::services`, `TickInput`'s readiness field, `Server` with clients, seats, the rule for a bind dropped without a despawn (`Server::forget` itself deferred), `Client` with two worlds and whether they share one solver pool, how `app` computes the boundary build ID, `ErrorPolicy::MILESTONE_4`. In `lactose-asset-api`, `AssetResidency::hold_table`, a hold on an exact table (D201). `lactose-persist` gains nothing: who a player is is decided (decision 5.8), and the facade writes it as the session's contract. It states what the project review found open (decisions 5.3, 5.9 and 5.15). The journal's header records what a replay builds with, beside the build ID: the region policy, the pinned set, the layout's content hash, gravity and the region collision budget. It records no period, since no solver rebuilds at one (decision 5.16). The facade says where a client's worlds take gravity and the collision budget from, and what refuses a client whose values differ, since the handshake compares neither. The driver builds from the header alone, refuses what it cannot honour, and fetches tables and baselines from a store. The journal is numbered segment files, each written once by `Io::replace`, and the facade names the ticks a segment holds. A `Leave` that cancels a held join also reaches the applier. A checkpoint records every `ClaimedBy`, `StreamingAnchor` and `StreamingTarget` row and the readiness the world holds. Readiness is withdrawn through the frame, and the facade says which worlds hold at all. And what the review of that pass asked (decisions 5.2, 5.8 and 5.9). `Client` keeps a full frame and the frames behind it until the frame's regions have answered, for five seconds at the most, and resyncs once for a region that failed, whether by its lookup, the limit, its bundle or a world's sync point, with `Stop` at a second failure of the region that holds the player's own character and the reason in it. A load refused for an entity the client still holds elsewhere is counted against its region, as any refusal is (D201). A region left out by the limit asks once more when its lookup answers, a full frame staged behind a held one replaces it, and a `JoinAccepted` empties the hold. A seat taken ends the old connection without a `Leave`. A journal ends before its first missing segment or its first segment of another session, each segment carries its session's identity, a clean stop writes a short last one, and a failed write goes to the policy. And what `net-facade`'s review asked (decision 5.17): a recorded run calls the packer's task at a fixed point of its frame and is given each region's document a fixed number of ticks after its cut | `net-facade` | The facade; the decision text for rows 104, 109, 116 and for the pool; each rule here as a sentence of `crates/sim/README.md` or `crates/app/README.md` that the test of the lane building it names | 6 |
| `journal` | `Journal::services` and the physics snapshot's byte form, the journal's bytes with their header, the writer that hands each segment to `Io::replace` on the IO pool and a short last one at a clean stop, the reader, which ends a journal before its first missing number or its first segment of another session, the replay driver in `lactose-app` with its store step, the build script's two build-dependencies in a commit of their own, the check of `cargo xtask` that a member's build script is named by its manifest, with the `build` line in `lactose-task`'s manifest and `lactose-app`'s (D201). In `lactose-sim`, the two session rules `session-design` states: a `Leave` that cancels a held join also reaches the applier, and a checkpoint records every row a session wrote (decision 5.9). Crosses four crates, and `lactose-io` is not one of them; a third round expected | `session-design` | Rows 109, 116; criterion 2's test in process; a session recorded under decision 5.2's policy with a pinned region replays equal from its header alone, and a journal whose header the driver cannot honour is refused; a join, a second join held and a leave end with no claimed row; a checkpoint taken with a `StreamingTarget` live replays equal; a journal with one segment missing replays to the tick before it and reads nothing past the gap; a segment of another session ends the journal, as a missing one does; a damaged segment refuses it (D201); the cost of the hash a journaling server takes every tick, as a figure of its own | 9 |
| `table-hold` | `AssetResidency::hold_table` (D201) in `lactose-asset-api`'s reference store, in `lactose-asset`, and in the store `lactose-app` keeps for a world with no cooked content (`stream.rs`): the hold's step, its own loads, its answer and the generation, two holds on one table, a hold of each kind sharing a version. It merges before `client-worlds`. With `reviewer-concurrency`, since a step takes the store's lock | `session-design` | Closes row 292; a conformance check and a broken-store switch for each of the eight rules of `crates/asset-api/README.md`, "Residency", *A hold on a table*; a test in `lactose-asset` that a table hold follows nothing, so that a mount and a retirement ask for no version on its account; the cost of one hold's step at a region's table size | 8, beside the floor |
| `save-paths` | The disk-full and corrupt-save paths in `lactose-app`'s policy, and what a damaged section binds. Since D175 a saved section that cannot load is the refusal of its region's load, found when the region is wanted, and it reaches no source of the policy. So a `StreamRefusal::Load` of a saved section gets a `Source` of its own, and `crates/app/README.md`, "Saves and loads", and `ErrorPolicy`'s doc, which still describe a `load` that fails, are rewritten to D175 (decision 5.15) | `journal` | Section 19's two paths; rows 44, 160 (2); a join into a region whose saved section cannot load: the refusal reaches the policy once, the region stays out, and the section is carried unchanged into the next save | 7 |
| `server-regions` | A server with thirty-two scripted anchors in the headless binary: what a resident region and a step that takes one in or lets one go cost it, the server's two budget numbers, the host budget's share, and the bound of decision 5.10 if its figure asks for one. The measure tool cuts `--out`'s directory and the build's target directory from what a file quotes. A third round expected if the bound is built | `save-paths` merged | Rows 288, 317, 318, 319, 321; the loads a second that the server cancels and the most tasks of cancelled loads at once, for the row on them (D201); result file `server-regions`, which no hand edits | 9 |
| `net-scene` | `game-sim`: a player's character moved by its input over the terrain's collision, in the walk's form, and a dynamic capsule for the solo traversal (decision 5.4); a session applier that spawns the crowd once, gives each join a new character, fails a `Join` for a player who has one and despawns the character at the leave; a `Server`-world system that despawns a character no player claims, so that a world started from a save doubles none (decision 5.8); the mover's two border rules: a character's row moves to the neighbour region only once its position is a margin past the border (decision 5.2), and a character whose destination region is not loaded is stopped at the border, row and position both, until the region enters (decision 5.15), by a test of the region under its position, so that one already past the border is not moved back, goes no further and changes no row (decision 5.2); `RegionPolicy`'s doc and `crates/sim/README.md`, which say a neighbour within the streaming radius is loaded, corrected to requested; the seeded routes the swarm and the traversals walk, the solo route at 4 m/s and, for the capsule's walk that `net-replay` records, at 1 m/s (decision 5.4). Another player's character carries no replicated row that changes every tick but its transform and `anim::state`, or the lane names the row for the packer's list where no client reads it of an unclaimed entity and reports it where one does (decision 5.18). A third round expected | `session-design` | A recorded test of thirty-two characters walking their routes, joining and leaving, in which a leave leaves no row of its player; the routes cross every border of `walkers`; a character that stands on a border moves no row; a character whose neighbour is withheld stops at the border and crosses once it enters; one that stands past the border, inside the margin, when its region is withheld is not moved back, goes no further and changes no row; a world started from a save point taken with players joined holds none of their characters after the first tick their regions are simulated; a test that lists the replicated components of a walking character whose bytes change from one tick to the next, which are its transform, `anim::state` and what the packer's list names (decision 5.18) | 9 |
| `predict-claims` | A spike that names what makes a client's solver history depart and reads the claimed body's sleep state, with a result file. Then the planner's decision, D203: the lever of row 113, the sleep-state rule, and the claim policy's rules and the crate that declares it (decisions 5.11 and 5.16). The spike builds nothing, and commits the test `pair-order` turns: a capsule joined past a border, 429 corrections in ten minutes as the tree stands. The decision was taken twice, the second time after its review and a trial of four rounds, and names that one build | Nothing | Rows 113 and 114, their decisions; the text of the claim policy's row | 10 |
| `pair-order` | The lever of decision 5.16, on the owner's ruling (section 9). In the vendored Rapier, sixteen changed lines in the broad phase's update that sort a step's new pairs by their colliders' `user_data`, the lower first in each: the patch file, 32 changed lines of fifty with the two patches main carries, each change marked, and `vendor/README.md`'s record of the reason, the link and what drops it. In `lactose-physics-rapier`: a collider's `user_data` is its key with one bit set for a collider the solver moves, so what stands is first in a pair, and a collider's solver colours are given back before it is removed, with no patch. No public signature changes. The READMEs of `lactose-physics-rapier` and `lactose-predict` state the rule and its two gaps, a kinematic platform and a body that changes between fixed and dynamic. In the spike's tests, under the spike's exception: the test's own rebuild switch goes, `traversal_joined_past_a_border` is held to fewer than ten, a resync past a border joins it, and the trial's lists are committed. The trial's branch merges nothing, and the lane writes the change again. Reviewed as a determinism review (section 8.2). On criterion 3's chain. A third round expected | `predict-claims` merged; the owner's ruling | Row 113's part at 4. `cargo xtask vendor` passes the patch. What stands is first in a pair whatever the two keys are, and two movers go by key. What a pile reports no longer depends on the arena's history, by the test that asserts today that it does. A body under which 200 colliders are removed one after another has no colour taken. Each gap as a test of what happens today. The 23 arrangements at rest for 6,000 ticks: none moves and none wakes. The capsule joined past a border and the one resynced past it, fewer than ten each over the whole ten minutes. The trial's 136 runs and its eight pressed joins as ignored tests in release: fewer than ten in each of the 88 on the terrain, the eight of a changing pace and the eight clocks without a stall, and for the stalls, the slow walk, the pressed join and the crates the counts its own build gives, beside the trial's. Each list prints every correction's tick and its size in tolerances, with the scalar it was read on, which the trial's log does not name. One list is added to the trial's: the capsule's walk at 2 m/s, eight runs, counted and held to nothing, since the trial read no steady pace between 1 and 4 m/s. A short form of one join in the pull request's run. The spike's eight replays, their counts beside the baseline's, and its claim and thrown scenes counted. Every recorded test under SOUR's modes and in architecture mode, with the list of streams that moved, 9,636 of 20,270 rows in the trial. The step's cost at 288, 500 and 2,000 bodies beside main's, a steering figure | 9 |
| `bin-report` | `lactose-renderer`'s report of a light bin's overflow, which D194 asks of this plan: a counter the binning adds to atomically for each bin it lists more than 31 lights in, and a word of the region's report buffer beside the cull's counts, read where the cull's report is read (`crates/renderer/README.md`). Before it, as the lane's first commit, the M1's gate as the owner ruled it on 24 December 2026: `cargo xtask gpu` with no `--driver` runs the Metal step and the Vulkan step under KosmicKrisp, `--driver moltenvk` stays, the drivers a measurement runs under stay as they are, and `tools/xtask/README.md`'s texts on the gate follow. Small, with `reviewer-gpu`. Off every criterion's chain (decision 5.12) | The ruling's record on main, D154's addendum of 24 December 2026 | Row 298: the device test of forty lights over one bin reports that bin, a frame of 31 reports none, and a frame under `scene-500k`'s 256 lights reports what its bin table read back counts. The tool's unit test of what a run with no `--driver` gates on. The M1's gate as the lane leaves it, the Vulkan step under MoltenVK by hand, since the lane changes the binning's pass, and CI's lavapipe | 6 |
| `swarm` | `tools/swarm`, package `lactose-swarm`, a leaf: the bots of decision 5.1 with their scripted resync, failure report and change of pace, `cargo xtask measure net-32`, and a reader of a process's performance-core time and of its runnable time in `lactose-task`'s `measure` module, since a leaf forbids `unsafe`; the server binary reads it once a tick under the measurement (decision 5.2). `net-32` sets the server's cap for one address to its count of clients, which raises the cap on that address's ended connections with it, and prints the hellos the server left unanswered (decision 5.17). The bots' script keeps at most eight frames wanted and not yet delivered at once, resyncs among them, and brings the first joins in by that rule; beside `net-32`'s whole client the bots keep to seven, so that its frame is one of the eight. `net-32` prints the most wanted at once, the most that waited for a place, and for each join its time beside the fragments the channel sent again for its frame (decision 5.2). Its first figure is a bot's cost for a datagram. `net-32`'s result file holds the packer's waits by distance as the server printed them, and says whether the hold of decision 5.18 held | `net-client`, `net-input`, `net-scene`, `server-bin` | Criteria 1(b) and 1(c) in short form on the M1 under load; row 99's span; the two figures that void a run, printed; a tick's runnable time shown to rise by a scripted pause and to stay low without one; thirty-two bots on one address, each leaving and joining again, with no dial refused for its address; under the link, bursts of eight frames wanted at once, each join's time read beside its frame's resends, which keeps the script's number at eight or sets it to four (decision 5.2) | 7 |
| `remote-pose` | `lactose-presentation`: a remote character posed in the state its sample names, at the sample's phase (D204, decision 5.18). The schedule lends, for each remote row it sampled, the row's key, the sample's status and its `ReceivedPhase`, ascending by key. `Poses::pose` is given them with the two byte offsets of the wire's form, and for a row sampled `Interpolated` or `Held` it poses the row's `AnimState` with the bytes at those offsets replaced by the sample's, wherever the newest row stands; a blend is drawn only where the sample is of what the row itself is of, and is then the row's; a row sampled `Missing` and a row with no sample keep the rule that stands. The README's "Which phase a frame shows" and "Not in this crate yet", the sampling delay's sentence there, and one line of `crates/anim/README.md`. No source of another crate but the call sites it mends. Small | Nothing | Over a stream of one row that walks, idles, waves and walks again as a walker of the session does, told every 4 ticks and sampled 6 ticks behind at a frame's pace, every frame sampled `Interpolated` shows the state its sample names at the sample's phase, the shown phase never goes back within a state, no frame is posed from the newest row, and the stream crosses a transition both ways and each blend's end; a row sampled `Held`, before its first state and around a teleport, is posed at the tick its root is drawn at, and a character that stands at the start of state 0 leaves it when its sample does; a row sampled `Missing`, a row with no sample and every row of a world with no remote view are posed as before, bit for bit, and no existing test of the crate changes; a blend is drawn only where the sample is of what the row is of, and the two remainders are named and counted over that stream, the frames in which the phase stands across a change of what is playing and the frames of a blend not drawn; the pose's cost for 5,000 remote rows beside the figure the crate keeps | 5 |
| `session-ci` | The nightly's `session` jobs, record on linux-x64 and replay on linux-arm64, with the journal and the cooked packs it was recorded over uploaded as one artifact (decision 5.3); the Haswell-masked run, nightly, over the baseline of the recording tests; `measure.yml`'s legs for the server's x86 figures. A workflow change, pushed alone | `sour-arch`, `journal`, `server-bin`, `swarm` | Criterion 2 across machines; row 147; rows 85, 141, 146, 289 as a runner's figures | 7 |

**Order.**

| Track | Lanes, in order | Runs |
|---|---|---|
| N | `net-facade`, `net-transport`, `net-wire`, `net-pack`, `net-rate`, `net-input`, `net-client`, `net-scene`, `client-worlds`, `hold`, `client-bin`, `predict-budget` | 98 |
| S | `sour-arch`, `predict-claims`, `net-api-m4`, `pair-order`, `session-design`, `journal`, `table-hold`, `save-paths`, `server-regions`, `server-net`, `server-bin`, `bin-report`, `swarm`, `remote-pose`, `session-ci` | 104, without `table-hold`'s 8 |

The floor is 202 runs. Milestone 2 spent about 2.3 times its plan's floor, which makes this plan
expect about 465. Until D204 the floor was 192 and the expected count about 440: ten runs came
with two small lanes, `net-rate` and `remote-pose` (decision 5.18). Until the fifth pass the
floor was 181 and the expected count about 415. Eleven
runs came with that pass: nine for the lever's lane, a lane with a third round expected, and two for
`net-api-m4`, a lane of seven where it was a small lane of five (decisions 5.16 and 5.17). The sixth
pass moves neither figure: `pair-order` is nine runs, as `solver-rebuild` was. What D203 cost beyond
the floor is the trial's four rounds, its second text, that text's review, the mending of it, one
more reading and a second mending, about nine runs, which the expected count covers. With the lane
that is about eighteen, one over the ten to seventeen that the owner's answer on the two characters
was given on (section 9). If the owner answers that milestone 4 must hold the slow walk and the
pressed join, the floor rises by four runs and a build whose size is not known (section 9). The
history of the 181 follows.

The owner was told 171 and about 390 on 24 December 2026, the third draft's
figures, and then 177 and about 410 with `bin-report`, which the check against milestone 3's
record brought and the owner approved the same day (decision 5.12). A third round in `net-scene`
then made the floor 179, which the project review's findings ask of it (decision 5.15): the
border rule, the margin, the system that despawns an unclaimed character, and their tests. The
owner was told 179 in text the same day, with the expected count still about 410. The two runs
since are a third round in `net-facade`, which the owner was told of in text. That lane now
states what the packer keeps of a region before it opens, gives the wire a tombstone that names
a key, has the models load what a document holds, and reads the full frame's size before it
fixes its form (decision 5.2). The rules it restates took three rounds of review when they were
written, by the reviews `crates/net-host/README.md` names beside them. No other lane's count
moved, in the project review's pass or in the answers to the three reviews after it. Each takes
its findings as sentences of a contract or as tests inside a lane already sized. `server-net`,
which takes two findings and the end of an old connection, and `client-worlds`, which takes the
hold of a full frame and every way a region fails, are after `net-pack` the lanes most likely to
pass their floors. No lane is counted for a `VkDevice` lost under MoltenVK, which that day's
ruling on the M1's gate took out. The first draft's floor was 178. The first review took seven
runs out of `predict-claims` and folded `haswell` into `session-ci`, and put in a second reader
for two lanes' parsers and `reviewer-concurrency` for `client-worlds`. The second review moved
no run. The join budget is in `net-pack`'s scope (decision 5.2), and by the plan's count that is
no run: it is a rate and a count in the packer's schedule, inside a lane already sized at ten.
The channel's compressor is a call in `net-wire` and two tests, inside a lane sized at eight.

The longest chain is track N itself. Criterion 1's timing is read after `server-bin`, 67 runs in,
once `swarm` has merged on track S. Criterion 3 is read at the track's end. Track S is not in step
with it run for run. `predict-claims` needed nothing and ran while `net-facade` was in review, and
`bin-report` ran there too and has merged. The lever's lane did not: its first form fell, and
`pair-order` waits on a ruling. So the two tracks are counted from `net-facade`'s merge. Track N is
58 runs from there to `server-bin`'s merge. Track S is 56 runs from there to `swarm`: `net-api-m4`'s
seven, `pair-order`'s nine, and forty for the five lanes between them and `swarm`. It reaches
`swarm` two runs early and waits for `server-bin`, where the fifth pass had it five early.
`client-bin`, which needs `swarm` and starts after track N's run 84, starts no later.

Since D204 the lanes not yet merged are ordered over two build slots, which is what the disk bears,
and counted in floor runs from `net-pack`'s merge. That order replaces the count above from there
on, and the table's two tracks name the two slots. `table-hold` already runs on track S, the slot
`journal` left, and r is the runs it has left at `net-pack`'s merge, from 0 to 8. Track N runs
`net-rate`, merged at run 5, `net-input` at 13, `net-client` at 21, `net-scene` at 30,
`client-worlds` at 40, `hold` at 47, `client-bin` at 55 while r is at most 4 and at r + 51 beyond,
and `predict-budget` seven runs after it. Track S runs `table-hold`, merged at run r, then
`save-paths` at r + 7, which edits `lactose-app` as `table-hold` does and so waits for it,
`server-regions` at r + 16, `server-net` at r + 24, `server-bin` at r + 31, `swarm` at r + 38,
`remote-pose` at r + 43 and `session-ci` at r + 50. `server-net` waits for `server-regions`,
`net-input` and `net-rate`. Track N has the last two in by run 13, before `server-regions` merges
for any r, so `net-pack`'s fix round may still take three runs of that slot. Criterion 1's timing is
read when `swarm` merges, at run 38 + r, which is 38 to 46. The last lane ends at run 62 while r is
at most 4 and at r + 58 beyond, which is 62 to 66. An exact search over the orders of these lanes,
for each r, finds none on two slots that betters one of the two and worsens neither. Without
`net-rate` and `remote-pose` the same order ends at run 57 to 61 with criterion 1 where it is: the
ten runs cost five of elapsed time, all after criterion 1 is read.

One edge crosses the tracks early. `net-wire` needs `net-api-m4`, which is seven runs against
`net-transport`'s nine, so `net-api-m4` went first on its track and is in its fix round, as
`net-transport` is. `pair-order` is next, once the owner's ruling is in. If the ruling is not in by
then, `session-design` takes the track and `pair-order` follows it. One lane needs it merged,
`client-worlds`, which starts far later. It merges before `journal` and `net-scene` where the ruling
allows, since a checkpoint holds the backend's bytes and both lanes record streams the pair order
moves. If it cannot, it lists their streams among those it moves, and neither lane waits for it.

**`net-facade` is one facade and not two.** The wire's bytes and the crate's surface are decided
together, because the packer's delta baseline, the ack field and the reliable channel are one
design. What would change it: the first review finding the facade too wide to read, which splits
the wire's byte forms into a facade of their own, six more runs.

**`session-design` is a facade of an assembly crate.** `docs/agents.md`, section 2, gives a
facade to a crate other crates are written against, and here eight lanes edit `lactose-app`
one at a time, each against signatures the others must read. Without it `server-net` and
`client-worlds` each design half of one surface. What would change it: the first review finding
that `net-facade` already fixes everything `lactose-app` gains, which folds the two.

**`predict-claims` was a spike and a decision, and the decision names one build.** No criterion
reads a claimed body, and `walkers` holds nothing a player can claim. The spike measured fifty
thrown bodies at about 327 corrections a minute once the solver's history departs (row 113), and
rows 112 to 114 name predict's milestone 4 review. So milestone 4 named the trigger and decided the
lever, the sleep-state rule and the claim policy, ten runs, and milestone 5 builds the policy and
the sleep-state rule with the first interaction two players share (decision 5.11). This paragraph
named one thing that would change it: the dynamic capsule missing criterion 3's bound by its solver
history. The spike found that, after a full frame applied past a border, so the lever's build is in
milestone 4 as a lane of its own, `pair-order`, nine runs (decision 5.16). The decision was taken
twice: its first lever fell to its review and to a trial, about six runs that the floor does not
hold. What would change it now is that decision's own trigger.

**What a smaller plan drops first, and what each costs.** Three lanes of track S are on no
criterion's chain: `predict-claims`, ten runs, `server-regions`, nine, and `save-paths`, seven.
Dropping all three takes 26 runs from the floor and costs no criterion of section 22. Each has a
price of its own. `predict-claims` is free only while the dynamic capsule passes criterion 3: if it
misses, the lever is built with no decision behind it. `save-paths` is section 19's commitment that
disk full and a corrupt save each have a defined path at milestone 4, and dropping it re-gates that
sentence. `server-regions` cannot be moved by re-gating alone. Row 319 is gated "before a server
admits a second player" and row 317 "before a server runs a world for longer than a recorded
session", and `net-32` admits thirty-two players for ten minutes. Moving those rows to milestone 5
overrides the rows' own conditions, and D199 would have to say that it does: the server of `net-32`
then runs on one anchor's budget numbers with its regions unmeasured. The owner was asked on 24
December 2026, with the floor and the expected runs, and chose the full plan: all three stay.
`bin-report` is a fourth lane on no criterion's chain. It came after that answer, and the owner
approved it the same day (decision 5.12). `pair-order` is on criterion 3's chain and is no part of
that choice.

**Rules that bind every lane.**

- One lane at a time edits `lactose-app`: in order `journal`, `table-hold`, `save-paths`,
  `server-regions`, `server-net`, `client-worlds`, `hold`, `predict-budget`. `server-net` waits
  for `server-regions`' merge.
- `predict-claims`' spike is the one exception to that rule. It instruments one file of
  `lactose-app`, the test `crates/app/tests/spike.rs`, while `server-net` is in the crate. If
  `server-net` must edit that file too, the later of the two to merge rebases on the other, and
  both briefs say so. The spike merges before `client-worlds` starts, which re-bases the file.
- `pair-order` runs under the same exception. Of `lactose-app` it edits the spike's tests alone,
  `crates/app/tests/spike.rs` and the files under `crates/app/tests/spike/`, and it too merges
  before `client-worlds` starts. It crosses two more places, which its brief names (section 20): the
  vendored Rapier, with its patch file and `vendor/README.md`, and `lactose-physics-rapier`.
  `net-wire` crosses `lactose-core` for one file, `crates/core/src/alloc.rs`, and its brief names
  that (decision 5.17).
- One lane at a time edits `tools/xtask/src`. On track S that is the track's order. A lane of
  track N that adds a measurement, `client-worlds` for `net-replay` and `client-bin` for
  `net-solo`, says so in its brief, and the coordinator holds one of the two if both tracks
  would be in that directory.
- A lane that changes a GPU crate or a window test runs the M1's gate before its merge, as
  milestone 3's lanes did (`docs/plans/milestone-3.md`, section 3): `bin-report` and
  `client-bin`. By the owner's ruling of 24 December 2026 the gate is the Metal step and the
  Vulkan step under KosmicKrisp. MoltenVK has left it (decision 5.12).
- One condition goes with that ruling, since each driver catches a removed barrier the other
  misses (D154's addendum of 19 November 2026). The Vulkan step is run under MoltenVK by
  hand, `cargo xtask gpu --driver moltenvk --only vulkan`, before the merge of a lane that
  changes `lactose-rhi-vulkan`, `lactose-render-graph`, or a pass or a barrier that
  `lactose-renderer` or `lactose-terrain` records. A failure there holds the merge. Of this
  plan's lanes that is `bin-report` alone: its counter is a write the binning's pass gains,
  and the report's copy reads it (`crates/renderer/README.md`, "The cull's outputs").
  `client-bin` changes no pass by its scope, and takes the run if its diff changes one.
- Every GPU run holds the session's GPU lock and never overlaps a window test.
- A result file quotes no path of the machine that wrote it. The tool cuts them, and milestone
  3's record still had two directories cut by hand after the run, `--out`'s and the build's
  target directory (`docs/results/README.md`). `server-regions`, the first lane of this plan to
  add a measurement, has the tool cut both, so no file of this plan's quiet window is edited
  after its run.
- A system that writes hashed state is declared in a library and runs in a recorded test (D152).
  A new recording test joins `[harness]`'s list in the merge that brings it.
- `lactose-net` is outside the boundary, forbids `unsafe`, and is in `crate-tiers.toml` already.
  It declares no `#[system]`: section 8.1 gives every system, whatever it writes, to a
  `[boundary]` crate or a crate of `[lint_file_carriers]` (D152), and `lactose-net` is neither.
  So the claim policy is not `net`'s (decision 5.11). `lactose-app-server` joins
  `[feature_roots]` with its first commit.
- A recorded test passes a seeded source of randomness to both ends of `lactose-net`, so no
  recorded stream holds a cookie or a token the operating system drew (decision 5.8).
- An amendment of `lactose-net-host` after `net-transport` freezes it is an addition, and is
  called out in the change that makes it. A field of the wire that no shipped code has written
  yet may be replaced, with its constants, and is called out in the same way: the `substituted`
  field of a state datagram is (D200, the addendum decided before lane `net-wire`).
- A lane that moves a recorded stream says which and why, and merges alone.
- A lane that owes a finding of the project review (decision 5.15) is briefed with the finding
  and its probe, and its first review reads the test this section names for it.

## 4. Machines, workloads and result files

| Machine | What it can show | What it cannot |
|---|---|---|
| The M1 | Every timing of this plan, in a quiet window: the server's four frame workers and its network thread at frame-critical priority, the swarm in a second process at utility class, wherever macOS runs it (decision 5.1). The aarch64 half of criterion 2 and of architecture mode, at every merge | A server on Linux or on x86-64. A client and a server on two machines. Thirty-two whole clients beside a server |
| CI's linux-x64 runner | The server binary on its own platform: that it runs the session, writes a journal and mounts a pack. The x86 recording of criterion 2. A count that is a function of seeds | A timing: the runner is shared, and its figures are recorded as a runner's and held to nothing |
| CI's windows-x64 runner | The UDP transport's conformance and every recorded test on Windows | A client that draws. A timing |
| CI's macos-arm64 runner | The nightly's comparison, when it is given a machine | Anything a plan can wait on, while its queue is short |
| The hosted linux-arm64 runner | The pull request's aarch64 leg and the nightly's replay of the journal. A standard runner for public repositories, by the host's reference page (section 8) | A timing. That its job builds is shown by its first run and by nothing before it |

The M1's quiet window runs once, on a measurement commit named as D165 names one. It holds every
lane that changes a measured input: all of track N, `pair-order`, which changes the solver every
measurement steps, `server-regions`, `net-scene`, `swarm`, and `bin-report`, whose report is in the
whole client's frame. Its row is written as milestone 3's is, row 323. It runs a second time only if
the exit's step 8 rules a lane that changes a measured input (section 7).

| Measurement | Workload | Read against |
|---|---|---|
| `net-32` | The session: the server binary on `walkers`, the swarm's thirty-two bots, the link, ten minutes, each bot leaving and joining again at least three times, and once each asking for a resync, reporting an asset failure and shifting its pace. The script keeps at most eight frames wanted and not yet delivered at once, resyncs among them, from its first joins on, and seven beside the whole client, whose frame is the eighth (decision 5.2). Records each tick and its spans (inputs and sessions, the step, the journal's hash apart from it, the gather, the hand-off), which ticks applied a join or a leave, the tick that cut a join's documents among them (decision 5.17), the server's runnable time over each tick, each join's time with the frames wanted when it asked and the fragments its frame had sent again, the packer's send intervals, each bot's lateness, both processes' CPU time and the swarm's on performance cores, and each process's task role and thread count. Then five minutes with thirty-one bots and one whole client on the null device | Criterion 1(b): P99 of the tick under 16 ms, and every tick that applied a join or a leave under 16 ms, with the one repeat decision 5.2 allows. The plan's hold: P99 of the tick less its step under 9 ms. Criterion 1(c): the longest join under 2 s, the whole client's among them. Recorded: the maximum, each tick over 16 ms with its spans, the same session with one bot that never leaves, and the tick beside the whole client, held to nothing |
| `net-solo` | The server binary and one whole client on the null device, the link in the client's transport, the region policy of decision 5.2, the traversal for ten minutes, three runs for each of the two characters and a fourth of each that asks for a resync after the first border (decision 5.4). Ten joins of the whole client. Records the holds each lap met and the longest, each correction's tick and jump, and each resync with the ticks the character stood and its set-back | Criterion 3: fewer than ten corrections in each run, the fourth among them, a resync after the join counted as one and the count reported by cause. The route is run at 4 m/s, and a slow walk is not read here (decision 5.4). Criterion 1(c): the longest join under 2 s. Row 137: a hold after the join is a region that arrived late, recorded and held to nothing here |
| `net-replay` | In one process over the loopback pair under the link: `spike-net`'s eight replays re-based on `lactose-net`; the two traversals on the server's clock and under the clock script, each as it joins and with a resync after its first border, at the tick its row moves region and after its sixth border; and, under the script, each character for 1,500 ticks over link seed n with clock seed n, n from 1 to 24; and the capsule's walk of the route at 1 m/s, as it joins and with a resync after its first border (decision 5.4) | Criterion 3's bound for every ten-minute traversal at the route's pace. Under the script a correction that a substituted input or a resync caused inside the stall's window is counted apart, and a mismatch counts wherever it falls. Each resync and each correction's tick and jump recorded as `net-solo` records them, and the count reported by cause. For the twenty-four pairs, no correction outside the window that a substituted input or a resync caused, and fewer than ten mismatches in each. The walk at 1 m/s is recorded and held to nothing, and the exit states its counts, its bursts and its jumps beside the criterion (section 7). For the eight, the baseline written after `pair-order`'s merge (row 164); until then `docs/results/spike-net-apple-m1-2026-11-16.md` at `8941997` |
| `server-regions` | The headless binary with thirty-two scripted anchors walking `field-500k` apart and together, ten minutes, no network | Decision 5.10's figure; the server's two budget numbers |

A run of `net-32` or `net-solo` is no reading in four cases. The machine was loaded. A process
did not hold the foreground task role. The other two are the swarm's, and each voids one
verdict only, so that a slow server cannot void its own miss. A server whose ticks run long
holds the performance cores, the swarm is pushed off them and sends late: late bots are what a
miss looks like. So a bot that sent more than one in a hundred of its packets over a tick late
voids a run that passed, since a swarm that fell behind gave the server less to do, and never
a run that missed. And a swarm whose process spent more time on performance cores than one
core's over the run voids a run that missed, since a tick the swarm slowed is no finding
against the server, and never a run that passed.

A void run is kept. Its tick figures, both readings of criterion 1(b) among them, go in the
file with the case that voided it, and the two swarm figures are printed for every run. A void
run is repeated, and a measurement repeats at most twice. A miss in a void run is told to the
owner at the exit's step 8, whatever the runs after it showed. If a measurement ends with no
reading and one of its runs missed, the verdict is "not met" with the void case named, and the
owner rules on it; it is never "not read". "Not read" is for a measurement none of whose runs
showed a miss.

## 5. Decisions this plan takes

### 5.1 Thirty-two clients on one M1

A simulated client, a bot, is `lactose-net`'s client end with no world. It performs the
handshake, sends a scripted player's input sixty times a second with its redundant history,
decodes every datagram, acknowledges, keeps the receiver's books, acknowledges each region it is
told of after a seeded delay of at most six ticks, and leaves and joins by its script. Once in a
session, each at a seeded tick, it asks for a resync, reports an asset failure, and shifts the
pace of its sends within the clock estimator's bounds. A bot steps no world, predicts nothing
and draws nothing.

So a bot sends the server every kind of message a client sends, on a script. It does not send
them in the pattern a client's own state would produce: it never asks for a resync because its
state departed, and its acknowledgements never wait on a frame. What a server pays for a bot is
what it pays for a client that behaves. The difference is carried by a row (section 6).

Thirty-two bots run in one process of their own, `lactose-swarm`. The swarm drives its
thirty-two client ends from a few threads of its own and prints how many: `net-facade` gives a
client end a form its caller drives, so thirty-two bots do not bring thirty-two network threads.
The swarm's threads are of the background class, which on Apple is utility QoS
(`crates/core/src/thread_class.rs`). macOS does not confine that class to the efficiency cores,
and this plan claims nothing of where it runs.

The server binary runs in release in the first process. It has four frame workers and, by
architecture section 5.1, one network thread at frame-critical priority: five threads of the
highest class on four performance cores. The fifth is the server's own and is inside the
reading. Both processes take the foreground task role and print whether they hold it
(`lactose_task::measure::take_foreground_task_role`), since without it a timer at that class
can wake late. The link is injected in the swarm's transport, in both directions, so the
server's transport is the one that ships and nothing needs the operating system's packet
filter.

Whether the swarm disturbs the tick is measured in every run and not assumed. The file prints
each bot's send lateness and the swarm's time on performance cores, read from the process's
resource usage (`proc_pid_rusage`: `ri_user_ptime` and `ri_system_ptime`), and section 4 voids
a run on either, each for one verdict only. Thirty-two bots that each send sixty datagrams a
second and receive thirty handle 2,880 a second, so one core's time, the bound, is about 350
microseconds a datagram.
`swarm`'s first figure is a bot's cost for one. The server's own background work, its packer
among it, is of the swarm's class and competes with it for whatever cores macOS gives that
class. The file records the packer's send intervals, so a packer the swarm starved shows.

The review of this plan's first draft probed the question with a model: a C program with costs
it invented, on a machine under load. It steers and measures nothing of this engine. In it a
swarm at utility class spent 70 to 82 per cent of its CPU time on performance cores. The
server's P99 did not move with the swarm running: 4.33 ms against 3.76, and 10.27 against
10.29. The swarm sent 0.02 to 0.4 per cent of its packets over a tick late, until a datagram
cost a millisecond. At the lowest class the swarm left the performance cores and then sent
about half its packets late. So the swarm stays at utility class.

Thirty-two whole clients cannot run on the M1 beside a server whose tick is measured. Each
steps two worlds on frame workers, and the M1 has four performance cores, which the server's
threads hold. The tick would then be read under thirty-two clients' load on its own cores,
which is a reading section 20 rules out, and not under their traffic. So the criterion is
split. What a client's state converges to is shown in ticks by `session`, in one process, with
a replicated world for each of thirty-two client ends, on three platforms. What the server's
tick costs is shown in time by `net-32`, with bots. What a whole client's join costs is shown
in `net-solo`, alone, and once on the loaded server: `net-32` ends with five minutes in which
one whole client on the null device joins beside thirty-one bots, walks and leaves. Its join is
held to 2 s and its corrections are recorded. The server's tick in those minutes is recorded
and held to nothing, since the whole client's frame workers are on the server's cores.

If the swarm cannot hold its pace in any run and no run shows a miss, the M1 cannot read
criterion 1(b) at thirty-two. The verdict is then "not read", the figure at sixteen bots is
recorded, and the criterion is carried with its x86 half. A smaller swarm is not passed as the
criterion. Where a void run shows a miss, section 4 gives the verdict, and it is not this one.

What would change it: a second machine at hand, which takes the swarm off the M1 and lets whole
clients join; a bot's cost for a datagram over 100 microseconds, which `swarm` reports before
the quiet window.

### 5.2 Criterion 1: the session, the tick and convergence

**The session is `walkers`.** It is the one cooked world the tree streams, steps on a server
under SOUR and holds collision for: sixteen regions of cooked terrain, and `game-sim`'s 256
walkers, sixteen lights and camera target, 273 entities. The walk's session applier spawns them
at the first join into a region that holds no walker (`game/game-sim/src/walk.rs`), so
`net-scene`'s applier spawns the crowd once, in the walk's cell, and gives each player that
joins a character. The routes pass every player through the walkers' region, so a relevance set
reaches 304 other entities, the 273 and thirty-one characters, and the routes cross every
border. The link is criterion 3's: a round trip of 100 ms, one datagram in a hundred lost,
jitter under a tick, reordering within a frame, as the spike's link has them.

**The region policy is activation 1, streaming 2, release 2.** The default releases at three
regions, and on a grid of four by four that releases nothing, on either end. Under thirty-two
routes that cover the grid a server holds all sixteen regions whatever the policy, so `net-32`
reads no unload on the server; only `server-regions` reads one (decision 5.10). A client's own
set does move as it walks, which is what the hold and the solo traversal need.

Release at the streaming radius leaves no gap between the two, and architecture section 9.7 says
a region is released only outside a radius larger than the streaming radius. D118 and the code
ask less: `release >= streaming > activation`, checked at build
(`crates/sim/src/simulation.rs`), with the gap as the hysteresis. The sentence is amended in
revision 3.6 to D118's rule (section 6), and the policy stays.

The other course is a release radius of three, and it costs the milestone its unloads. A
region's distance is the larger of its two cell differences (D118), the grid's cells run from -2
to 1, and no cell is more than three from another, so nothing would be released on the server or
on a client. `net-solo` would then cross no region that enters or leaves a solver, row 302's
test and row 137's count would lose what triggers them, and once a client had loaded all sixteen
regions the hold would have nothing left to wait for. Getting them back takes `walkers` cooked
on a larger grid, which moves every recorded stream of the walk, or a second policy for the solo
runs. A third course, activation 0 with streaming 1 and release 2, keeps a gap and does release
on this grid. It simulates a player's own region alone, so every crossing enters a `Frozen`
region and the crowd stands frozen for every player outside its cell. Both are ruled out.

What the amendment costs is the guard the gap gave. With the two radii equal, an anchor that
goes back and forth over a border releases a line of regions and requests another at each
crossing (`crates/sim/src/region.rs`, `RegionPolicy::release_radius`). An anchor's position for
the policy is the region its row is in. So `net-scene`'s mover moves a character's row to the
neighbour region only once its position is a margin past the border, and back only once it is
the same margin past it the other way. The margin is two metres, half a second at the route's
pace, unless the lane's test asks for another. A character that stands on a border then moves no
row, held or not, and the routes still cross borders squarely. The stop at a border, for a
region the server has not loaded or the player's client has not acknowledged (decisions 5.9 and
5.15), tests the region under the character's position and not the region its row would move to.
A stop that tested the row's next region would let a character walk the margin's two metres over
collision that is not loaded. A character already past the border when its region is withheld,
as when readiness is withdrawn while it stands inside the margin, is not moved back, goes no
further, and changes no row.

**The tick is read two ways.** It is the wall time from a tick's start to the end of the last
pass that must finish before the next begins: the input sync point, the step and the gather.
Packing is off the critical path (section 9) and is read by its send intervals. Over all the
ticks of the ten minutes it is read at its 99th percentile, as D156 reads tick start, and held
to 16 ms. That alone is not the row's reading. A percentile over 36,000 ticks sets 360 aside,
and the session's 128 joins and 96 leaves are applied in about 224 ticks, so every one of them
could be over the bound and the percentile still pass. The row says "joining and leaving", so
those ticks are held one by one: every tick whose sync point applies a `SessionEvent::Join` or
`Leave` is under 16 ms. Such a tick is a held tick. The gather runs after the frame's ticks,
back to back (`crates/app/src/server.rs`, `run_frame`), and this reading counts it in the
tick, so the rows a join spawned are gathered in the join's own tick and no later tick is
held. The first join's tick spawns the walk's 273 entities and is not exempt. The maximum over
all ticks, and each tick over 16 ms with its spans, are recorded.

**A held tick over 16 ms is a miss, with one exception that is earned by a repeat.** One pause
of the operating system on one of about 224 held ticks would otherwise fail a ten-minute run on
a machine that is also the development machine. The server reads its process's runnable time
once a tick: the time its threads were ready to run and had no core (`proc_pid_rusage`,
`ri_runnable_time`), so every tick has the figure as a difference of two readings. A tick
spans several threads, the four frame workers and whatever else of the process was ready, and
the figure is their sum. For such a tick it bounds the delay from above and does not measure
it: four workers kept off their cores for the same 2 ms show 8 ms and delayed the tick by 2,
and a background thread that waited delayed it by nothing. So the figure can show that an
excess was not a pause, and it cannot show that one was. It is read that way only. A held tick
is set aside, and not yet a miss, when it is the only held tick over the bound in its run and
its excess over 16 ms is no more than its figure less the median figure of the run's other
held ticks. Every other held tick over the bound is a miss at once. A run with a tick set
aside is no reading and is repeated with the same script and seeds, so each join asks the same
work of its tick and a tick slow by its own work is slow again. A second held tick over the
bound, in that run or in a repeat, for whatever cause and whatever its figure, is the miss.
The repeats are section 4's two at most, and if neither is a reading the tick set aside
stands as the miss. `swarm` owes the proof that the figure moves: a run in which a scripted
process takes the performance cores for 20 ms shows the figure of the tick it hits rise by at
least that, and a run without it shows the figure low. If it does not show that, the exception
is dropped and a held tick over the bound is a miss.

**The tick less its step is held to 9 ms, and that hold is the plan's own.** The session's step
is light, and section 9.1 bounds a server's cost by its active entities, so 16 ms over this
world alone would show little. What milestone 4 adds to a tick is the network's part. Held to
9 ms, it leaves a step the 7 ms of milestone 1's two budgets, 4 ms for the tick and 3 ms for
the physics phase. Those budgets were set for eight performance cores and the M1 has four, so
the 7 ms is a mark and no promise of what a game's step costs here. The row's bound is 16 ms.
A run with the tick under 16 ms by both readings and the network's part at or over 9 ms is
reported as the criterion met and the plan's hold missed, with its spans. The owner hears of it
at the exit's step 8, and it is no "not met". The gather grows with the rows that changed and
its figure at 100,000 rows is row 99's. A server's capacity at the game's weight is milestone
5's to read, and a new row carries it.

**Converged** means the client has staged the full frame of its join, which replaces its mirror
outright (`crates/net-host/README.md`), and that what it then holds is what the server held. A
client with worlds has also applied it: it holds the frame until the regions it names have
answered, and the step that pops the frame loads them and applies its rows (the sequence below).
In `session` that is judged by state, at the step of the replicated world that applies the full
frame, within 120 ticks of the tick that applied the join. The test holds the session's sixteen
regions resident in the client ends' store before the first join, so no hold's length is the
machine's and each client's hash is a function of the seeds. For every entity of the client's
relevance set, each replicated row equals the server's row at the frame's tick. The wire
quantises the translation and the rotation of an entity the receiving player has not claimed, to
about a millimetre and to one part in 32,767, so an exact comparison cannot pass. For those two
values the server's side is passed through `lactose-net-host`'s own quantiser and back. Every
other field, and every field of an entity the player has claimed, its own character among them,
is compared exact. It is judged at the full frame and not later: under a budget that cannot
carry every change, a client's rows after it are of several ticks, by design.

What the quantiser may hide is a server's value wrong by less than a quantum that lands in the
same cell, and any fault of the quantiser itself, since both sides pass through it. Three tests
see a value that is wrong before it is quantised. The player's own character is compared exact.
`crates/net-host/tests/quant.rs` holds the quantiser to its bounds against the unquantised
value, with golden bits both architectures must produce. And the server's world hash, recorded
under SOUR in the same test, is of the state at full precision.

In `net-32` a join is judged by the receiver's books and timed on the bot's clock, from its
first datagram to its full frame decoded whole, so the handshake and its cookie are inside the
2 s. A whole client's join is timed to the step that applies the frame, so its load is
inside its 2 s (criterion 1(c)). A leave is half by message and half by silence.

**The full frame of a join is too large as the wire stands, so the channel compresses it and it
has a budget of its own.** A walker's replicated rows are 448 bytes in memory and 412 with its
pose quantised: `Walker` 40, `Transform` 56, `Velocity` 48, `MeshInstance` 8, `AnimRig` 16,
`AnimState` 24, `AnimParams` 72, `RigidBody` 40 and `Collider` 144, by their size assertions. A
body gains its `Velocity` at the first write-back (`crates/physics-api/src/components.rs`), it
is replicated, and the wire does not quantise it. `RootMotion` and `SimPose` are transient. 256
walkers are about 105 kB before keys and headers, and the lights, the camera target and
thirty-one characters bring a join's spawns to about 115 kB. `SendBudget`'s default is 1,100
bytes a packet and thirty packets a second, 33 kB a second. The spawns alone take about three
and a half seconds of it, and the criterion is missed before the handshake is counted.

The frame holds more than its spawns. It carries each relevant region's `RegionRelevance`, and
with it the region's overlay (`crates/net-host/README.md`, "Interest and the packer"). The walk
spawns its crowd at run time, so in the crowd's region every entity is a record of the overlay
with its persistent components whole (section 15.2), and each of a walker's nine components is
persistent as well as replicated. That document is about 115 kB of values again, and `net` sends
it as `Overlay::encode` writes it, not compressed (`crates/persist/README.md`, "The diff"). No
cell of the grid is more than two from the crowd's, so every join and every resync carries it.
The frame is then about 230 kB as the wire stands, seven seconds of the default budget.

No digest spares a join the document. Section 9.3 lets a server send a digest that a client
verifies against a copy it has cached. `Client` hands `RegionRelevance::to_bundle` no cached
overlay (`crates/app/src/client.rs`, `Core::relevant`; `crates/app/README.md`, "The client's
frame", step 2), so a `Digest` is refused as a version mismatch, and that is a region that
failed. A client that joins holds no copy to match. A region whose entities move has another
overlay at every tick, so a copy matches only where nothing has moved since it was sent. So no
digest is sent at milestone 4, and a region's overlay travels whole.
`RegionRelevance::with_digest`, the client's cache and `OverlayRequest` are built by no lane,
and a new row carries them to milestone 5. What would change it: a session whose regions seldom
change, where one document is sent to a client again and again.

Of a walker's bytes, 208 are equal from one walker to the next as the walk spawns them: the
collider, the body, the rig and the mesh. The parameters' 72 are equal for about three
neighbours in four, since their walking flag differs between the others. A walker's velocity
seldom equals its neighbour's. So in a full frame a component's record that equals the same
component's record of the entity before it can be coded as a repeat, in a bit. That leaves about
150 bytes a walker and, with 4 to 16 bytes of header an entity, 45 to 49 kB for the spawns. It
does nothing for the documents, whose bytes are `lactose-persist`'s.

So the server's reliable channel compresses a message before it fragments it: one zstd frame at
level 3, as `RegionRecords::encode_section` writes a save's section
(`crates/persist/README.md`), under a named cap on what a message may expand to. Only the
server's end compresses. A client's messages are a few bytes each, and a server that expands
nothing hands no stranger's bytes to a decompressor, which is C code and no parser of this
project's (decision 5.8). D129 accepted, as a cost of whole components, that `net` sends the
relevance message as it is, and D199 replaces that clause (section 6). A full frame is one
message, so the compressor reads its documents and its spawns together, and a spawn's
unquantised components are bytes its region's document already holds. A region's document
outside a full frame is compressed the same way. What that leaves of the frame nobody has
measured, and the repeat may take from it or add to it. `net-facade` reads it before it fixes
the frame's byte form, by a probe over the merged crates that it does not keep: one join's
documents and spawns on the session, in bytes, as they stand, with the repeat, compressed, and
compressed with the repeat. The compressed form is the wire's, and the repeat is built only if
it takes a tenth or more off it. The reading is the open half of row 120, the relevance
message's size.

The frame also has a budget of its own, in `net-pack`'s scope. The packer sends a full frame at the
tick's rate, sixty packets a second and 66 kB a second, to at most four clients at once, each from
its frame's request until the channel reports the frame delivered, since the receiver stages nothing
before the frame is whole. D200 counts the place from the request and not from the first fragment,
since a frame cut and then kept waiting for a place would be sent stale (decision 5.17). A frame of
45 to 49 kB then takes about 0.7 s, and 1.4 s at the default budget. The handshake adds two round
trips, 0.2 s. With one datagram in a hundred lost, about one join in three loses a fragment, and in
nearly half of all sessions some join of the 128 loses a fragment's resend as well, so the longest
join waits on two resend delays. `net-facade` states the reliable channel's resend delay with two
resends in view. A client that joins while four others hold the join budget waits for a place, and
places are given in the order of asking. A connection whose place makes no progress for
`UNREPORTED_STALL_SECONDS` is ended. A place held that long and three times its frame's sending
time, from the frame's queueing, is given back with the connection kept. A connection's requests for
a frame are spaced by `RESYNC_SPACING_TICKS`, and an admission's frame and a full gather's neither
wait nor count (decision 5.17). So at these figures eight frames wanted at once are the most the 2 s
of criterion 1(c) allows: the fifth to the eighth wait 0.7 s and take 0.7 s, 1.6 s with the
handshake and before any resend, and a ninth would wait 1.4 s.

The bound is on what is wanted at one time, and not on what joins in one instant. The sixth pass
wrote "no more than eight within a frame's sending time", and its review showed that rule to miss
the 2 s by the plan's own figures. Four places deliver four frames in 0.7 s. Eight clients that join
0.7 s after eight others find four frames still wanted, and the longest join is 2.3 s. The
thirty-two first joins brought in eight every 0.7 s would reach 3.7 s. A resync's frame takes a
place as a join's does: D200's "neither wait nor count" is of the spacing of one connection's
requests and not of places (`crates/net/README.md`, "The join budget"). So the swarm's script keeps
at most eight frames wanted and not yet delivered at once, resyncs among them, and brings its first
joins in by that rule. It starts a join or a scripted resync only while fewer than eight frames are
wanted, its bots' and the whole client's together. `net-32`'s last five minutes join one whole
client, held to the same 2 s, and with eight bots waiting its frame would be the ninth, 2.3 s. The
swarm cannot see another process's wait, so its bots keep to seven for those five minutes, one
fewer than the script's number, and the whole client's frame is at most the eighth. `net-32` prints
the most wanted at once and the most that waited for a place.

Eight leaves almost no room for a resend at 1% loss. A fragment is sent again one and a half round
trips and a receipt interval after it left, 0.2 s on the link. A join of the second four ends at
1.8 s if one resend delays it and at 2.0 s if two do, and a resend of the frame that held its place
before it delays it as one of its own does. The review's model of eight at once under 1% loss put
2% to 26% of such bursts past 2 s for a frame of 49 kB, by the payload it assumed, and 1% to 2% at
45 kB. Nothing has measured it. `swarm` finds out before the quiet window. Its short form on the M1
brings bursts of eight in under the link and reads each join's time beside the fragments the channel
sent again for its frame (`ChannelCounters::resent`). A join past 2 s whose frame, or the frame
before it in its place, was sent a fragment again sets the script's number to four, which is 0.9 s
before any resend by the same arithmetic. The file states the number the run used, and the owner is
told it if it is not eight.

`session` keeps the same rule, and until this pass no sentence held its script to one. Its bound is
120 ticks from the tick that applied the join, so the handshake is outside it, and a frame's 0.7 s
is 42 ticks. The fifth to the eighth frames wanted wait 42 ticks and take 42, which is 84 before any
resend. A ninth would wait 84 and end at about 126. So `session`'s seeded script keeps at most eight
frames wanted and not yet delivered at once, resyncs among them where it asks for one, from its
thirty-two first joins on. A resend's 0.2 s is twelve ticks, so a join of the second four has room
for two. The test is recorded and its times are ticks, a function of its seeds: a script that passes
once passes at every run, and the lane that proves the test sees a miss at its first. A join that
ends past 120 ticks for its resends sets the script's number to four, as the swarm's is set, and the
lane's hand-back says so.

Both numbers of the join budget are deployment parameters of the server binary.
`net-pack`'s first figure is the session's full frame under the link, in bytes and in ticks from the
join to its last fragment handed off, alone and with eight clients joining at once, and the count of
four moves on that figure if it must.

Those times stand on a frame under 50 kB, documents and all, and the plan counts on that in the
form `net-facade` fixes. A review built the crowd's frame at these component sizes, with its
framing guessed, and ran zstd at level 3 over it: about 240 kB as it stands and about 24 kB
compressed, with the repeat taking under 1 kB more off. That is an estimate over a synthetic
frame, and no figure of the shipped encoder. At 24 kB the default budget alone would carry the
frame in about that time. The join budget stays all the same: it costs no run (section 3), and
the estimate is no figure. If the probe reads the frame over 50 kB, the join budget rises in
proportion, so that the frame's 0.7 s stands, and the row on a host's upstream takes the new
rate. What would change the course: a compressed frame over 100 kB, which would ask of a home
line over four times the default budget for each client that joins. A full frame's documents
then leave out what its spawns carry beside them. That parts the relevance message from the
save's records, which section 15.2 says it holds, and the amendment goes to the owner with the
probe's figures before `net-wire` starts.

A compressed message's length decides how many datagrams carry it, and the link drops by a seed,
so `session`'s recorded hashes need the compressor to write the same bytes on aarch64 and on
x86-64. `net-wire` owes a golden message that both compress to the same bytes, as
`crates/net-host/tests/quant.rs` holds the quantiser's bits. If they differ, a recorded session
cannot carry a compressed frame, and one sent as it stands does not fit `session`'s 120 ticks.
That goes to a planner's decision before `net-pack` starts.

**A client holds a full frame until its regions answer, and the server waits for no client.**
Two rules say when a region is open to a client, which is when the packer may name its entities
to it. Outside a full frame, a region opens at that client's `ClientReady` for it. A full
frame's regions open with the frame, and `Client` keeps a staged full frame, and every frame
staged behind it, out of its worlds' inboxes until each region the frame names has answered from
the store. A client loads nothing before its first full frame: it learns its regions from it.

The first rule is for a client whose store answers `Pending`. Were a region open once the
channel had delivered its relevance, as `crates/net-host/README.md` has it today, such a client
would not have loaded the region, would refuse the spawns of a frame its receiver had
acknowledged, and would never be sent them whole again. The second rule is the receiver's doing.
From `JoinAccepted` until the full frame is staged it stages nothing
(`crates/net-host/README.md`, "Handles and packets"), so no region change reaches `app` and
nothing loads: a frame the server kept back for acknowledgements would wait for good. A bot,
which acknowledges when it is told, hides both. The receiver's rule itself, `JoinAccepted`,
`ResyncRequest` and `StagedFrame::full` stand, since `lactose-predict` and the models are
written against them.

*A join.*

1. The handshake ends and the `Join` enters the next frame (decision 5.8). The server sends
   `JoinAccepted`, whose tick is the full frame's, and cuts the full frame for that tick: every
   relevant region as a `Relevant` stamped with it, and every entity that resides in one. As
   merged.
2. The frame goes out on the reliable channel under the join budget. The client holds one of the
   budget's four places from the frame's request until the channel reports the frame
   delivered. Nothing on the server waits for a client's load, so no client waits in a place.
3. The receiver stages nothing until the frame is whole, then stages it and each frame after it.
   As merged.
4. `Client` asks its store for the baseline and the table of each `Relevant` in the frame. It
   keeps the frame, and the frames staged after it, in order, out of both inboxes until each
   lookup has answered `Ready` or `Failed`. To both worlds that is more of the frame's flight,
   which is forty-two ticks at the join budget before any hold. `crates/predict/README.md`,
   "Reconciliation", rules 1 and 2, take a full frame popped late together with the frames
   between its tick and the restart, and the replicated world catches up as after a stall (row
   104).
5. `Client` then pushes the frame and the frames behind it, which reach the prediction world's
   inbox once that world has popped the full frame, in a step of its own (D201). The step that
   pops the full frame loads each region from the answer the hold took and asks the store nothing
   again, so no region falls out between its answer and its load. The hooks apply the frame's
   spawns. A region that answered `Failed` is left out (below).
6. The client sends `ClientReady` for each region once it is in both worlds, echoing the frame's
   tick as the stamp. The server sets the player's readiness for the region through the frame
   (decision 5.9). Until the region it stands in is acknowledged, the character stands where the
   join put it.

*A resync.* The same path (section 9.3), from the client's `ResyncRequest`.
`ClientInterest::resync` starts the handles and the ring over, as merged, and clears `ready`,
and the server withdraws the player's readiness through the frame (decision 5.9). The full frame
is cut at once and sent as a join's is. Until it is staged the receiver stages nothing and the
worlds step on with what they hold, as merged. `Client` holds the frame as at a join. A region
it has loaded answers at once, since a client keeps resident what its loaded regions were built
from, by the hold row 292 decides, so a resync's hold is over the regions the client lacked. The
step that pops the frame unloads every region and loads each relevant one from its message, as
`StagedFrame::full` says, and the client acknowledges each again under the new stamp. No
`Relevant` travels apart from the frame, so no loaded region is asked to load again and refuses.
The character stands from the withdrawal to the acknowledgements, about the frame's flight and a
round trip, and its client is set back by what it predicted meanwhile. `client-worlds` records
the stand and that distance, and criterion 3 counts the resync as one correction (decision 5.4).
What would change that cost: a set-back felt in play. `ready` is then kept across a resync for a
region the client reloads from what it holds, which needs a message by which a client withdraws
a region whose reload failed, and that is milestone 5's.

*A region that fails.* A region's load fails in four ways. Its lookup answers `Failed`. Its
lookup has not answered when the hold has lasted its limit, which is five seconds unless
`session-design` finds a reason for another. Its bundle cannot be built
(`RegionRelevance::to_bundle`, `crates/net-api/README.md`, "The relevance message"). Or a
world's sync point refuses it (`crates/sim/src/region.rs`, `load`). One rule holds for all four:
one resync for the region, and out at the second. At a failure `Client` goes on without the
region. The region's spawns are refused and skipped, a cost `crates/net-host/README.md` accepts
already for a region that a step folds into no load. The failure goes to the policy
(`Source::Cooked`) and the client asks for a resync, as section 14 has it. The count is the
region's. It outlives the resync it asked for, and is cleared when the region is loaded in both
worlds and acknowledged or an `Irrelevant` takes it from the client, and by nothing else. A
full frame that does not name the region is no such leave: the client cannot tell a region that
left from one the server left out of the frame, so that frame leaves a region with a count one
failure from out, a region that was out included (D201; `crates/app/README.md`, "The session",
*A region's content*). The reason is what `Client` keeps
today, a count by frame and a record the resync clears (`crates/app/README.md`, "The client's
frame", steps 2, 5 and 8): the full frame that answers is a new frame, so a region that failed
again would ask again, without end, with the character standing throughout. Under the rule that
frame tries the region once more, under the same limit. If it fails again, in any of the four
ways, the policy logs it and nothing more is asked, with one exception: a second failure that
is a refusal by the prediction world's sync point resynced that world, which predicts from what
it has until a full frame rebuilds it, so the client asks for that frame although the region is
out and the frame tries nothing of it (D201). The client plays without the region, no
`ClientReady` is sent for it, and the server holds the player at its border. A region is
acknowledged only once it is in both worlds, so one that a single world refused is out as well.
If it is the region the player's own character stands in, the second failure is `Stop`: that
client has no character to show, and its seat goes by its leave or its timeout. The packer goes
on naming the region's entities to that client, and they go on being refused. That is accepted
at milestone 4. Every refusal is counted (D201). A load refused because the client still holds
one of its entities elsewhere (below) is no fault of the region's file, and the client cannot
tell it from another refusal. It is met by a `Relevant` outside a full frame alone, and a region
whose failure has asked for a full frame is tried by a full frame alone, which is the last
frame of the step that pops it, in either world, and whose step unloads every region before it
loads any. So it is a region's first failure and costs a resync, but in one corner: a region
with one failure that a full frame did not name is tried once more by its next `Relevant`, and
a refusal there puts it out, until its next `Irrelevant` or the next full frame that does not
name it.

The limit is no proof of a damaged file, since a store may only be slow. So a region left out by
the limit asks once more when its lookup answers `Ready`, by one more resync. `Stop` stands, so
that no client waits for ever, and says whether it was a failure or the limit. The handshake
compared the hash of the cooked data (section 9.1), so a lookup that answers `Failed` is a file
damaged on one machine. A `Relevant` outside a full frame keeps no frame back and has no limit.
It fails in the other three ways, is dropped, and falls under the same rule.

*A relevance that changes during the hold.* The hold is over the regions the full frame names,
the client's relevance as it stood when the frame was cut, and no region change lengthens or
shortens it. A region that leaves after the frame's tick is an `Irrelevant` in a later staged
frame, which waits behind the full frame. When one step pops both, the fold makes no load of the
region (`crates/net-api/README.md`, "The staged frame"). Where two steps pop them the region
loads and unloads, and an acknowledgement sent between is for a region no longer relevant and
changes nothing. A region that enters after the frame's tick is a `Relevant` in a later frame
and is folded as any change outside a full frame: kept while its lookup answers `Pending`,
loaded at the first step it answers `Ready`, and acknowledged then, which opens it to the
packer. An acknowledgement that echoes an earlier stamp changes nothing either. A character that
stands, at a join or after a resync's withdrawal, moves no row, so a relevance seldom changes
during a hold. The sequence does not rest on that. A second full frame can come during a hold,
since a clock snap asks for a resync whatever the client holds. A full frame staged behind a
held one replaces it and every frame before it, with a limit of its own. A `JoinAccepted`
empties the hold as it resets the inboxes.

*What leaves a region before it opens.* Outside a full frame a region is sent at one tick and
opens at a later one, when the client has loaded its document and said so. In between the client
holds what the document placed, and the packer has named none of it to that client. An entity
the server destroys in that time, or moves out of the region, is one the client holds and has no
handle for. `crates/net-host/README.md` leaves that case open ("Not converging, and open for
`lactose-net`"): the entity stands on the client until its region unloads or a full frame comes.
Its window was one delivery on the channel. This decision makes it a delivery, a load and an
acknowledgement, with no bound while a lookup answers `Pending`. One departure is worse than a
ghost. An entity that walks from such a region into an open one would be spawned there, and the
load of the region it left would then be refused, since a load that names a key live elsewhere
on the client is refused (`crates/ecs/src/bulk.rs`): a resync in ordinary play. So the packer
keeps the departures, and that part of the open case is closed.

For each client, and each region sent to it and not yet open, the packer keeps a set: the keys
of the entities that resided in the region at the tick its document was cut and have left it
since, destroyed or moved. That tick is the stamp of the region's `Relevant`, so `server-net`
cuts a document at its stamp and shares it only between clients of that stamp. How the packer
knows who resided there then, by keys kept at the cut or by a tick the mirror keeps for each
entity's region, is `net-facade`'s to state. Four rules hold of a set.

1. An entity in such a set is not named to that client: no spawn, no row, no move and no
   tombstone, in whatever region the server now has it. So the packer never puts it elsewhere on
   the client while the document that placed it may still load.
2. When the region opens, its residents enter, as merged, and each entity of its set is sent
   what became of it. One that resides in an open region enters there, whole beside its move, as
   `crates/net-host/README.md`, "Moves", sends an entity that moves between two named regions.
   One that was destroyed, or resides in a region not open to the client, leaves with a
   tombstone: `Destroyed`, or `Left` naming the region the server has it in, which the merged
   rules for an owed tombstone keep true from then on. One that has come back is a resident. One
   that another set still holds waits for that set. The set is then dropped.
3. A tombstone names the key wherever the client may hold no handle for the entity: for an
   entity of a set, and for any entity whose whole send under its present handle the client has
   not acknowledged. The second is a resident that leaves after the opening and before its spawn
   has arrived, and it is the mend `crates/net-host/README.md` names under "Not converging".
   `StagedFrame::despawns` is keyed by origin key already (`crates/net-api/src/staged.rs`), so
   the hook and both worlds take it as they take any tombstone. `net-facade` says how the wire
   names the key and how the receiver stages it.
4. A set ends when its region opens, when the channel reports the region's `Irrelevant`
   delivered, at a full frame, and with the connection. A region that leaves unopened is sent no
   tombstone at its leave, since the client's unload takes what its load placed. Its set holds
   until the leave is delivered: a datagram can overtake a region change, and an entity named in
   an open region before the client had let go of the document would meet the refusal after all.
   Once the leave is delivered, each entity of the set that no other set holds is sent what
   became of it, as rule 2 says at an opening: the document of a region that has opened since
   may have placed it as well. A tombstone for an entity the client does not hold does nothing.

The state is bounded. A set holds only entities that resided in the region at the document's
tick, so it is no larger than that count, and an entity that enters the region later never joins
it. A client has one set for each region sent and unopened, and one for each leave of such a
region that the channel has not yet delivered, which the reliable channel's cap on undelivered
messages bounds. It takes the place of the model packer's `pending` entry
(`crates/net-host/tests/common/mod.rs`), which starts with a region's `Relevant` and ends at its
delivery, at the region's leave and at a resync. The set ends at the acknowledgement where that
entry ends at the delivery, and at the leave's delivery where that entry ends at the leave. A
full frame clears every set. `ClientInterest::resync` drops them with `ready`, the frame's
documents are all cut at its own tick, its regions open with it, and whatever leaves after that
tick is named to that client under a handle. An acknowledgement opens a region only when it
echoes the stamp of the region's current `Relevant`. One that echoes an earlier stamp answers a
document the client no longer holds: it opens nothing, and the set of the region's return stays
as it is. Rule 3's second case asks for no state of its own: a packer that codes its deltas
against what a client has acknowledged knows already which whole sends those are.

What it costs: an entity that walks out of an unopened region into an open one is not shown to
that client until the first region opens or its leave is delivered, which is the client's load
and a round trip. `crates/net-host/README.md` accepts the like already for an entity that moves
into a region the packer may not name. What stays open is an entity the client still holds
elsewhere when a document that places it loads. Two orders do it. In the first, two documents
cut at different ticks both place the entity, which moved from one region into the other between
the cuts while the first was unopened. In the second, the client holds the entity under a handle
in an open region, the entity has moved into the region being sent, and its `Left` tombstone is
not applied when the load runs: it is lost, or waits for its place in the budget, or is popped
by the step that loads, since a step loads before its hook runs (`crates/sim/src/systems.rs`).
The load is refused, and the client resyncs once for it, to a frame whose documents are of one
tick. The first needs a region still unopened at the client's next border crossing, half a
minute later at the route's pace. The second needs only an entity that crosses into a region as
it is sent. The models and `session` count the two apart. What would change it: either refusal
in `session` or from `net-32`'s whole client. The packer then sends a client no region that
holds an entity of one of that client's sets, or one that owes it a tombstone, until the set has
ended and the tombstone is acknowledged.

*What ends each wait.* A client's hold ends when every lookup has answered or the limit has
passed. A change kept outside a full frame ends at its lookup's answer, at an `Irrelevant` or at
a full frame, and keeps no frame back. The server keeps no frame back at all. Its one wait is
the hold of a player at a border, which ends at a `ClientReady`, a leave or a timeout. A
region's set of departures is no wait: it ends at its opening, at the delivery of its leave, at
a full frame and with the connection.

*What it restates, and who does.* The receiver's rule, `JoinAccepted`, `ResyncRequest`,
`StagedFrame::full` and the fold stand as merged. So do the model receiver's `awaiting_full` and
the model packer's `resync`, which names every relevant region at a full frame. `net-facade`
restates seven texts of `crates/net-host/README.md`: the rule that the packer names a region's
entities once the channel has delivered its relevance; "A full frame's regions count as
delivered", which becomes regions that open with the frame, on the client's hold; the bullet on
`ready`; the sentence that the channel's report of a delivery is what the region rule waits on,
which the join budget and a region's leave now read; "Moves", which gains the entity of a set;
the tombstone, which names a key where the client holds no handle; and "Not converging, and open
for `lactose-net`", of which the entity that leaves between a document and the acknowledgement
of its whole send is closed and the rest stands. It restates `ClientReady`'s doc in
`crates/net-host/src/message.rs`, whose tick becomes the stamp it answers, and the sentence of
`crates/net-api/README.md` on a spawn that was lost. In `crates/net-host/tests/common/mod.rs` it
restates the model's `delivered`; its `relevance` and its load, which gain an overlay, so that a
load places what the document held and not a region's cooked entities whatever the server holds;
and `CookedChurn::reaches`, which today keeps a departure out of the window before a region is
named. `session-design` restates four texts of `crates/app/README.md`, and `client-worlds`
builds them: `Client::push`, which enters every frame at once; step 2 of "The client's frame",
which leaves a `Pending` region out of the fold and resyncs once for each failing frame; steps 5
and 8 of it, whose record of what was reported the resync clears; and "Streaming", *The remote
client*. D199 replaces the sentences of D121, D131 and D175 that say the same (section 6).

*The times.* With a frame just under 50 kB, a bot's join that holds the join budget is 0.2 s of
handshake and 0.7 s of frame, 0.9 s before any resend. One sent at the default budget throughout
is 1.6 s, which leaves little, so the count of four is read on `net-pack`'s first figure. A bot
holds nothing. It acknowledges after a seeded delay of at most six ticks, which the hold at the
border reads and the join's time does not. A whole client's join is longer by its load, which
follows the frame and does not run beside it. `client-worlds` records a join's hold over
`walkers` with nothing resident, and `net-solo`'s ten joins read it under the link. What would
change it: a hold over half a second. The join's relevance is then sent ahead of the frame,
after `JoinAccepted`, as a notice that a client warms its store from and nothing else reads, so
the load runs during the frame's flight. That is one message more of `lactose-net-host`'s, an
addition after its freeze, and it changes no rule above.

*What shows it.* A bot that acknowledges when it is told cannot. The model client of
`crates/net-host/tests` gains a store that answers `Pending` for a seeded number of ticks. It
holds a full frame until the frame's regions are loaded, loads a later region when its store
answers, and acknowledges only what it has loaded. Its load places what the region's document
held, by an overlay the model server cuts at the stamp. Over joins, resyncs and regions that
leave and return, `assert_converged` holds, no spawn is refused for a region whose load was
pending, and no entity of a region that entered outside a full frame is named before its
`ClientReady`. Entities are destroyed, and moved to open and unopened regions, between a
region's document and the acknowledgement of their whole sends: `assert_converged` holds and no
load is refused. The case left open is counted apart, by its two orders: the model counts a load
refused for an entity the client still holds elsewhere, resyncs as a client does, and converges.
`net-facade` owes that against the model packer and `net-pack` against the real one.
`client-worlds` owes a join and a resync over a store with nothing resident; a client whose
store fails one region, which is sent two full frames and no third, and the same for a region
whose overlay is refused at the sync point; a region left out by the limit, which loads by one
more resync when its store answers; a region whose load is refused twice for an entity the
client still holds elsewhere, with a full frame that loaded it and its acknowledgement between
the two, which is not out (D201); and `Stop` for the player's own region, with the reason it
gives.

No quantiser for an unclaimed entity's `Velocity` is built in this milestone. Coded in 12 bytes,
as a position is, it would take 36 of the 92 or so bytes that change in a walker each tick: its
pose, its velocity and its animation state. In a full frame it may save nothing. A velocity sent
whole is bytes its region's document already holds, and the channel's compressor reads both. It
is an addition to `lactose-net-host`, and a new row carried it. It is decided (D204, decision
5.18): no quantiser is built, since an unclaimed entity's `Velocity` is not sent when it
changes. The decision was taken from `net-pack`'s
figures.

For a host at home the figures are these. Thirty-two players at the default budget are 1,056 kB
a second, about 8.4 Mbit/s of upstream before headers. The session fills it: at whole records a
client's budget carries about one update of the crowd a second, and the priority accumulator
spreads it. The join budget adds about 0.26 Mbit/s for each client that is joining, for about
0.7 s, and about 1.1 Mbit/s with four. A host whose line carries less lowers either budget, and
a join then takes longer in proportion. `net-pack` read the crowd at the default: a walker's
transform reaches a client once in 1.9 seconds, which decision 5.18 answers with no larger
budget. The 2 s is read at the defaults, and a new row carries
what a home line bears.

The two readings of the tick, and the repeat a held tick may earn, are the owner's answer of
24 December 2026 (section 9). What would change the rest: a network's part between 6 and 9 ms,
which goes to the owner with its spans before the exit and not at it; a join over one and a
half seconds in `net-32`, which is reported the same way; a runnable time that does not move
with a scripted pause, which drops the exception for a held tick.

### 5.3 Criterion 2: the recording

A recorded server session is the server binary's journal (section 15.5): the inputs of every
tick as the sync point applied them, with the world hash of every tick beside it. It is replayed
from its start, which needs no checkpoint. The replay from a checkpoint taken with contacts live
is `journal`'s recorded test, in process (row 116).

**The journal's header says what its world was built with.** A replay builds a world and then
applies the frames. What it builds with decides hashed state and is in no frame: the region
policy, the pinned set, the layout whose cells the policy counts in, gravity and the region
collision budget (`crates/sim/src/journal.rs`, `crates/physics-api/src/service.rs`). The session
of this plan runs a policy that is not the default, so a replay built at the defaults would part
from its recording at the first release. So the header records them beside the boundary build
ID, the layout by its content hash. The replay driver builds from the header alone and refuses a
journal it cannot honour. The policy does not change after the build until a frame carries the
change, which is the overload ladder's, at milestone 5 (decision 5.11).

**A replay needs the recording's packs.** A journal holds a region's table as its `VersionTable`
and its baseline as a hash, and the driver fetches both from a store
(`crates/sim/src/journal.rs`). So the nightly's artifact is the journal and the cooked packs it
was recorded over, and both aarch64 machines replay that pair. A store that lacks a version or a
baseline the journal names is a refusal, and never a hash that differs.

**A hosted runner's recording is an x86 recording.** The journal is a record of inputs and
hashes. What the criterion asks of the recording machine is that x86-64 code computed those
hashes, at the baseline `.cargo/config.toml` pins, and a hosted linux-x64 runner does that. It
is also the only place the server runs on its own platform. Which x86 features the host has is
the Haswell-masked run's question, not this one's.

**It is replayed on two aarch64 machines.** The hosted linux-arm64 runner replays the nightly's
journal in the same run. The M1 replays that run's artifact at the exit, and after any merge
that changes a boundary crate before a nightly has replayed one. A journal replays on the build
that wrote it (`crates/sim/README.md`), so the replay refuses a journal whose boundary build ID
is not its own, which holds the ID equal across platforms.

What would change it: a hash that differs, which is a finding and calls for the two machines'
logs, as section 22 says of the spike.

### 5.4 Criterion 3: the characters and the count

**The criterion is read with two characters, and both are held.** The first is in the walk's
form: a kinematic capsule placed by a ray on the cooked collision, moved by its player's input
(D190). It is a function of input and height. It exercises the input path, the tick's alignment
and a ray against cooked collision, and it touches no contact of the solver. D1 calls this
criterion the test that determinism is doing its job, and a character with no contact asks
nothing of the solver. So the second is a dynamic capsule that rests on the terrain by the
solver's contacts, on the same route. Each is held to the bound, in `net-solo` and in
`net-replay`. The spike's baseline is 0 corrections a minute for the kinematic character and
0.1 for the dynamic capsule on the server's clock, and 0.9 and 1.0 under the clock script, over
an arena's floor and not over cooked terrain. D190 names milestone 4 predicting walkers as what
would change its form; this plan keeps the form for the crowd and for every character of
`session` and `net-32`. Thirty-two dynamic capsules would touch one another, and a contact
between claimed bodies is corrected by design (section 9.4) and read by no criterion.

**A correction is a reconciliation that re-simulates,** whatever caused it: a mismatch, a
substituted input or a repair. The count starts at the tick the join's full frame is applied. Row
100 says one correction follows a join or a resync for a body moving at the full frame, and leaves
milestone 4 to accept it or to re-simulate from the frame's tick. This plan accepts it and counts
it. At a join the player has seen nothing to snap from. A resync after the join counts as one
correction, whether or not a tick is re-simulated. A count of re-simulations alone would miss it.
The character stands from the withdrawal of its readiness (decision 5.2), so at the restart the
client's state can equal the server's and nothing is re-simulated, though the player has stood for
about a second and been set back. `net-solo` and `net-replay` record each resync, the ticks the
character stood and its set-back; corrections before the acknowledgement takes effect are part of
that one. A client that asks for a frame twice within five seconds waits the second time, by the
spacing of decision 5.17, and that wait is recorded apart from a resync's stand. The bound allows
nine in a run. A resync's full frame is 0.7 to 1.4 s old when it is applied, so by the project
review's arithmetic a character running at 4 m/s stands about 3 to 6 m back until the first frame at
or after the restart corrects it. Nothing has measured it. `client-bin` sizes its blend against the
distance `net-replay` records, and against each correction's tick and jump, which `net-replay`
records as well. Corrections that remain come in bursts a tick or two apart and not one at a time,
so the blend is sized for a burst (decision 5.16). The link's loss causes no resync by itself. A
clock snap, a frame behind the ring or too old for it, and a region that failed each cause one, and
each is then a correction of the criterion.

**The capsule is read where it failed: after a full frame applied past a border.** `predict-claims`'
spike found the case this decision's first reading missed. A client that joins as the session starts
holds the bound. One whose full frame is applied after the server's solver has taken a region in
since it created the capsule does not: 323 to 395 corrections in ten minutes after a resync past the
first border, and 371 to 800 after a join past it (decision 5.16). At milestone 4 a join creates its
character, so the case is met by a resync, and by a reconnect inside the timeout, which keeps the
character (decision 5.8) and applies a full frame as a resync does. So each character is read with a
resync as well. `net-replay` reads three more traversals of each, on the server's clock and under
the script: a resync scripted after the character's first border, one at the tick its row moves to
the neighbour region, and one after its sixth border. `net-solo` reads one more run of each, with a
resync asked for after the first border. Each run is ten minutes and is held to fewer than ten, its
resync counted as one. A shorter run proves nothing here. The spike's corrections came in three
stretches, about ticks 5,000 to 11,000, 16,600 to 18,600 and 24,400 to 30,400, with almost none
between.

The clock script stalls the client once, for thirty frames, and the criterion's link has no stall.
So under the script what the stall caused is counted apart, and nothing else. The stall's window
opens at the stall's first frame. It ends at the tick of the last input the server substituted for
the stall, and never later than sixty frames after the stall's end, which is where the spike's own
assertions end it (`crates/app/tests/spike.rs`, `STALL`). Inside the window a correction that a
substituted input or its repair caused, and a resync, are set apart. A mismatch counts toward the
bound wherever it falls, inside the window as outside it, since a solver departs there as anywhere.
The drafts before the fifth pass set the sixty frames apart whole and the fifth pass set the window
apart whole, and its review found that either hides a mismatch. Nine of the baseline's corrections
under the script fall in the stall's cycle, for either character, and `net-replay` reports them by
cause. On the server's clock and in `net-solo` nothing is set apart.

**The seeds are named, and one pair is not the estimator's proof.** `net-replay`'s count is a
function of two seeds, the link's and, under the script, the clock's. The criterion's replays run
the spike's own pair, `LINK_SEED` and `CLOCK_SEED` of `crates/app/tests/spike.rs`. The spike read
twenty-four other pairs, link seed n with clock seed n for n from 1 to 24, 1,500 ticks each, under
its own estimator. Four of them counted ten or more outside the sixty frames, on the terrain and on
a flat floor alike, three asked for a second resync just past them, and one run of ten minutes
counted 27. That is substituted input after the stall and no finding about the solver. So
`net-input` owes its estimator a proof over those twenty-four pairs and the spike's: outside the
window no input is substituted and the clock does not snap, the window ends within its sixty frames,
and a stall costs one resync at the most (section 3). `net-replay` reads each of the twenty-four for
1,500 ticks, for each character, under the script. That length is enough there, since what a clock
seed changes is the stall's recovery and not the solver. Held in those runs: no correction outside
the window that a substituted input or a resync caused, and fewer than ten mismatches in each, since
a run that may count mismatches without limit holds nothing of the solver. The trial of decision
5.16 read the stall again under the pair order, in eight runs of ten minutes drawn unseen. Three
counted 20 to 32, every correction within 400 ticks of the stall, from a steering input the server
held while it substituted for those the stall lost. That is the estimator's to mend, and the same
proof holds it.

**Every correction outside the window counts, and the count is reported by cause.** A mismatch, a
substituted input and a resync are each one correction of the bound. `net-replay` and `net-solo`
report the three apart, and a second resync of one stall apart again, so a count over the bound
names what caused it. Nothing leaves the bound by its cause.

**Static geometry is `walkers`' cooked terrain,** bound into the prediction world's solver by
reference (D174). The character runs at 4 m/s, which crosses a region of 128 m in 32 s. The grid is
four regions by four, its cells from -2 to 1 (`tools/scene-gen/src/terrain.rs`), and the crowd walks
circles of two metres inside the cell at (0, 0) (`game/game-sim/src/walk.rs`). `net-scene` lays the
solo route around the twelve outer cells: a lap is twelve borders and 1,536 m, 384 s, so ten minutes
are a lap and a half and at least twelve borders. Under decision 5.2's region policy the cells three
away, on the far side of the grid, are released and loaded again as the lap goes, on the client and,
with one anchor, on the server. So regions enter and leave the prediction world's solver on the
path, and the hold is on it. A walker is no static geometry, and a touch against one is a
misprediction section 9.4 expects. The route never enters the crowd's cell, and no outer cell is
more than two from it, so the crowd is neither touched nor released.

**The criterion's words hold more than this reading does, and the reading is looser than they are.**
The words are "solo traversal over static geometry", and D199's reading of them in section 22 names
no pace. The reading here is one route over cooked terrain at 4 m/s. A walk at 1 m/s over the same
terrain is a solo traversal over static geometry too, and so is the walk of a capsule that joined
pressed along a static box. The kinematic character touches no contact, so it asks nothing of the
solver at any pace, and it is read at 4 m/s alone. The dynamic capsule misses the bound in both, in
some runs, with the lever of decision 5.16 built. The trial read at most 26 corrections in ten
minutes for the slow walk, with four runs of eight at ten or more, and 50 for the pressed join, with
five of eight. They come in bursts: ten to eighteen within a few seconds in most slow walks that
miss, and up to fifty in the five seconds after a pressed join (decision 5.16). Nothing built in
milestone 4 holds them, and the one candidate that holds both breaks play. So the reading is not
widened to a bound the plan knows it would miss, and it is not passed off as the criterion whole. A
reading at one pace, taken after a slower pace was seen to miss, is looser than the words it reads,
and this plan says so wherever it states the reading.

`net-solo` and `net-replay` hold both characters at the route's pace, as joined and after a resync.
`net-replay` also reads the capsule's walk of the route at 1 m/s, as it joins and with a resync
after its first border, and records the counts, the bursts and each jump, held to nothing. `walkers`
holds no static box, so `net-replay` does not read the pressed join. Lane `pair-order` commits its
eight runs as tests, and the record carries that lane's figures for it beside the trial's (decision
5.16). The best verdict open at the exit is therefore "met as restated", and the restatement is the
owner's ruling and no reviewer's (section 7). Plain "met" is not open for criterion 3, whatever the
route counts. The sentence that would write the pace into section 22's reading is held: no merge of
this plan applies it, and it goes in at the exit if the owner restates the criterion there. The
owner is told now, in this plan's words, and is asked one thing: whether milestone 4 must fix the
two cases, or the owner rules at its end, with the figures, whether they may wait for milestone 5
(section 9). The second of those is no leave to end so. It puts the ruling at the exit, where "not
met" stays open. Pushed crates are no static geometry and no criterion's: section 9.4 expects a
claimed body in contact to be corrected, and they are owed with the rest at milestone 5.

**The criterion is read twice.** `net-solo` reads it with real clocks, two processes and the UDP
transport. `net-replay` reads it in one process, where the count is a function of the seeds and
is the same number on every platform, which is how its x86 half is read without an x86 machine.

That both characters are held is the owner's answer of 24 December 2026 (section 9). That a resync
counts, and that each character is read again with one, are this plan's readings, stricter than the
one the owner answered on, and the owner is told of both (section 9). That the route's pace is the
reading, with a slow walk recorded and not held, is this plan's reading too. It is looser than the
criterion's words, and so it is no reading the plan may take by itself: the owner is told of it in
the same place, with the figures, is asked whether the milestone must fix the two cases first, and
otherwise rules on the restatement at the exit. The first draft named what would change the rest: a
count at or over ten for the dynamic capsule alone, a finding about the solver's history in the
prediction world (row 113), which brings that lever's build into this milestone. `predict-claims`
found it before any lane read the criterion, and decision 5.16 builds the lever. What would change
the rest now: a count at or over ten for the capsule at the route's pace with the lever built, which
opens decision 5.16 again; a count at or over ten for the kinematic character, which the exit
reports as it finds it; a seed pair for which no estimator inside the facade's gain ends the window
in sixty frames, which `net-input` reports with the pair, and a planner's decision follows, three
runs; the owner answering that milestone 4 must hold the slow walk and the pressed join, which
brings a probe, a planner's decision and a build of unknown size into this milestone (section 9).

### 5.5 Machines: what is read, and what is carried

| Criterion | The M1 reads | CI reads | Carried |
|---|---|---|---|
| 1(a) | `session` at every merge | `session` on three platforms, compared | Nothing |
| 1(b) | `net-32` | That the server binary runs the session on linux-x64 | The tick on an x86-64 machine: not read, and carried to milestone 5 |
| 1(c) | `net-32`, `net-solo` | Nothing | A join on x86-64, with 1(b) |
| 2 | The replay of the nightly's journal | The recording on linux-x64 and the replay on a hosted aarch64 runner | Nothing |
| 3 | `net-solo`, `net-replay` | `net-replay`'s count on linux-x64 and windows-x64 | `net-solo` across two machines, to milestone 5 |

Milestone 4 exits on the M1's files and on CI, as D151 closed milestone 1 and D197 milestone 3.
D197 left to this plan which x86 machine reads milestone 4's timings: none does. The server
ships for Linux on x86-64, and no such machine has ever been at hand; a PC, when one returns,
runs Windows. The hosted runner's figures are recorded, marked as a runner's and held to no
budget (section 20: a number taken while other work loads the machine proves nothing). One
alternative is on record and is not planned: a sitting on a rented dedicated Linux x86-64 host,
for the rental and about three runs, with the repository's code on a machine outside the
owner's hands.

Rows 129 and 141, which the owner sent to milestone 4 on 23 December 2026, are read at a PC's
first session if one is at hand before the exit. Otherwise their Windows halves are not read
and are carried to milestone 5 with what D197 carries. Row 141's Linux half is the runner's.

A gate on a hosted macOS runner holds nothing while that queue is short. No lane of this plan
and no step of its exit waits on one: the M1 is the aarch64 machine of record, and the nightly's
macos-arm64 comparison is read when it runs.

### 5.6 Architecture mode on every pull request

A pull request's `sour` job becomes one job for each of three legs: linux-x64, windows-x64 and
linux-arm64. The third is the host's `ubuntu-24.04-arm`, a standard runner for public
repositories by the host's reference page (section 8). Each leg runs the pull-request modes and
emits its baseline hashes, and `sour (architecture)` compares them. The nightly keeps every mode
on the three platforms of section 20 and adds the linux-arm64 leg. The x86-64-v3 pin of
`.cargo/config.toml` is a rustflag of x86-64 targets and does not reach the new leg.
`deny.toml`'s graph targets name no aarch64 Linux, so `sour-arch` adds
`aarch64-unknown-linux-gnu` and `cargo deny check` then reads what that leg builds. That the
job builds there is shown by its first run and by nothing before it.

The M1 holds the comparison whether or not a hosted aarch64 leg ran. The merge gate already
runs `cargo xtask sour run --pr` on the M1 (`docs/agents.md`, section 4). It now emits its
hashes, and after the push the coordinator compares them with the linux-x64 file of that
push's run. So every merge has an x86 against aarch64 comparison within the hour.

**A push to main is not cancelled by the next.** `ci.yml` groups its runs by ref and cancels a
run in progress when the ref moves, so a second merge can cancel the run whose linux-x64 file
the M1's comparison needs. `sour-arch` takes main's `sour` legs out of that rule. Until it
merges, the coordinator compares against the first run that completed at or after the merge,
with the M1's hashes emitted at that run's commit.

If the Windows leg passes 10 of its 15 minutes, it runs the baseline alone. It did, and run
51776003112 was then cut at 15 in the baseline, so it runs the baseline of the recording tests
alone (`sour run --mode architecture --recording-only`), and the push's Windows check jobs launch
the rest (D202's addendum). If `session` at thirty-two clients takes the job past that mark on any
leg, the pull request runs it at eight and the nightly at thirty-two.

The float `%` lint (row 90) lands in the same lane, as D149 placed it. The Haswell-masked run is
nightly and not a pull request's: it runs under an emulator, over the baseline of the recording
tests alone, and its cost is not known (row 147). `session-ci` wires it with the nightly's other
jobs, so an emulator of unknown cost is not in the lane every later merge waits on.

What would change it: the linux-arm64 leg's first run failing to build the pinned toolchain,
nextest or the vendored Rapier, which leaves the pull request with two x86 legs and the M1's
comparison until the leg is mended.

### 5.7 The transport, weighed three ways

The first draft chose the engine's own transport because it brought no dependency, and the
first review showed that reason gone. A server that listens on an open port owes a keyed
cookie, a secret each connection holds and a source of randomness, however it is built
(decision 5.8). The second draft called one library's record sound without reading its
advisories, and the second review showed that false. So the three ways are weighed here by one
measure. For the cost: runs, what the project maintains, what `deny.toml` must admit, what
encryption then costs. For the record: how many security advisories each published in 2026, of
what kind, how fast each was fixed and by whom. And what each is exposed to, in D167's manner.
The records are from the projects' public pages, read on 24 December 2026 (section 8 lists
them). None was built.

| | The engine's own, over UDP | A library of the netcode kind | QUIC, through `quinn-proto` |
|---|---|---|---|
| What it is | `Transport` over the standard library's socket, with the handshake of decision 5.8. Nothing is encrypted | A sans-IO implementation of the netcode protocol: connect tokens, a challenge, every packet sealed under ChaCha20-Poly1305. `renetcode` 2.0.0, or its fork `renetcode2` 1.0.2 | A sans-IO QUIC state machine with TLS 1.3 through rustls, with streams and unreliable datagrams |
| Runs | In section 3: `net-transport` 9, `net-wire` 8 | About 5 more: an adapter in place of the handshake, a read of the library's parser, the dependency's review, and how a host's key reaches its players | About 10 more: those, certificates minted and pinned, and `net-wire`'s reliable channel built again over streams |
| Crates added | `hmac` 0.12.1 and `subtle`. `sha2`, `digest` and `getrandom` are in the lock already | About twelve, of the RustCrypto tree | About forty, `ring` among them |
| Licences against `deny.toml` | MIT or Apache-2.0, and BSD-3-Clause for `subtle`: all allowed | The same | `ring` 0.17.14 is "Apache-2.0 AND ISC", and both are allowed. The rest of the tree was not read |
| Ours to maintain | The handshake and the reliable channel, which no one outside reads | The pin, and a read of a small crate at every release | The pin of a large tree, moved on the day of each advisory. A C toolchain for each target of the merge gate's cross lint, since `ring` builds C and assembly (`docs/agents.md`, section 4) |
| Advisories in 2026, and their kind | None, which says nothing of code not yet written | Five. Three of high severity on the protocol's reference implementation, each a reuse of a nonce under one key. Two on the fork: one moderate, a malformed packet that panics the server before authentication, and one low | Eleven: ten of high severity and one moderate, on five days from March to September. By their titles, five are a remote peer's panic, four its exhaustion of memory, one a stream limit passed and one a receive loop that spins. Five were read in full, and one of those panics a server with a single packet, before the handshake |
| Fixed how fast, and by whom | Nothing yet. When there is, by this project alone | The reference's three in the versions their advisories name, by its author. In `renetcode`, none: its last release is of January, and an issue that reports two of the reference's three and the fork's two has had no maintainer's reply since 16 October. In the fork, four of the five: the reference's first two by that date, its own two on the day, by one maintainer. November's is not established | Each of the four read in full on `quinn-proto` is fixed in a release of the day it was published, by more than one maintainer. The advisories' five dates are those of five of the year's six releases. By far the most used of the three |
| Exposed to, by kind | A remote panic and memory exhaustion, in parsers and a reassembly that are new and that few will read. Decision 5.8's requirements, harness and second reader hold them, and nothing proves them. No nonce reuse, only because nothing is encrypted | All three, as its record shows. A stranger without the host's key reaches no parser of ours | A remote panic and memory exhaustion, as its record shows, some before the handshake. Its nonces are TLS's. A peer who completes the handshake reaches our parsers above it |
| What a reader on the path gets | Everything: the session, the token and the player key, and with them a player's voice | Nothing, under a key the host shares with its players | Nothing, under the host's certificate |
| Encryption | Later, as a second backend behind `Transport`: about 12 to 15 runs | Built | Built |

**The advisories, by project.** The netcode protocol's reference implementation published
GHSA-3x95-24j9-7448 in July, GHSA-v29p-3vj4-vg4f in September and GHSA-8mrq-q9c6-h23v in
November, the last fixed by a new version of the protocol. `renetcode`'s open issue lists the
first two and, since December, the fork's GHSA-p4vx-8g65-v56q and GHSA-35rr-vvh3-mj56, as fixed
in the fork and not in `renetcode`. The fork has made about thirty releases in two years and
extends the protocol beyond the standard. QUIC's eleven are on the project's advisories page,
dated 9 March, 22 June, 17 August, 14 September and 30 September: ten on `quinn-proto` and one
on `quinn-udp`. The five read in full are GHSA-6xvm-j4wr-6v98, GHSA-4w2j-m93h-cj5j,
GHSA-2hv7-gw8g-gpq5, GHSA-465w-v9q3-7j98 and GHSA-6pp4-4cxf-xf88. Whether each reaches a server
that sends datagrams and limits its streams was not checked.

**The records do not separate the three as the second draft said.** Sixteen advisories in one
year across the two libraries say one thing. A transport that many people read still has
packets that crash it or fill its memory, and a protocol that encrypts still finds ways to
reuse a nonce. The engine's own transport is exposed to the first two kinds in the same
places, a parser and a reassembly buffer, and has fewer readers. It is spared the third only
because what a nonce protects is not built. Writing it ourselves makes none of them go away.
Decision 5.8's guards are requirements on code not yet written: the parsers are required not
to crash the server, and no test proves that they cannot. A panic aborts this server
(architecture section 5.1), whichever code panicked.

**What the records do separate is who answers.** Each of QUIC's advisories read in full came
with its fix, from a project with more than one maintainer, and a pin moved on that day closes
it. `renetcode` has released nothing since January and has not answered the issue. Its fork is
one person's and is not shown to carry November's fix. If a library were taken today it would
be QUIC, at twice the runs of the netcode kind and with a C toolchain at the merge gate. The
netcode kind is not recommended on this record at any date.

**Encryption would defend nothing that exists at milestone 4, and the seam makes waiting
cheap.** No build leaves the owner's machines before decision 5.8's row is decided. With one
machine at hand, every session of this milestone is over loopback. An encrypted backend behind
`Transport` is an addition of about 12 to 15 runs, chosen on the record of the month it is
needed. A year in which that record moved sixteen times is the reason not to choose a year
ahead.

**So the transport is the engine's own, over UDP and unencrypted, and an encrypted session is
never the engine's own protocol.** The owner chose it on 24 December 2026, with the two
libraries and their costs beside it (section 9). It does not rest on either library's record.
It rests on nothing being exposed at this milestone, on the seam, and on the cost now: five or
ten runs, twelve or forty crates, and for QUIC a C toolchain for every target of the cross
lint. `lactose-net` implements `Transport` over the standard library's socket, on the network
thread. `lactose-net-host` already holds the model: datagrams of at most 1,200 bytes, a packet
sequence, an ack field, a ring from packets to entities. It adds `hmac` and no `unsafe`, and
`lactose-net` stays out of section 21's table. When a session is encrypted, it is by a library
reviewed outside this project, chosen then, as a second backend. Until then the engine's own
transport is for players a host trusts, and decision 5.8's row holds every build on the
owner's machines.

That backend is an addition and no second build, because of where the seam is.
`lactose-net-host`'s `Transport` already carries connection identity, events and disconnect
reasons, so all of decision 5.8 sits behind it. `net-facade` keeps it so and owes a later
backend three things. A join's credential is opaque bytes the backend defines. The player key
travels in the backend's handshake and in no message of the wire above it. A datagram leaves a
backend 32 bytes of headroom, 1,200 under 1,232. With those, an encrypted backend passes the
same conformance suite and nothing above it is built again.

It rules out a C or C++ library behind FFI, which would add `lactose-net` to section 21.

What would change it: a build that is to leave the owner's machines, which brings the
encrypted backend's choice due; the owner knowing, before `net-facade` starts, that strangers
will join a server. QUIC now is about 27 runs for the transport and the wire, and the engine's
own with a backend after it is about 29 to 32, so on that knowledge QUIC now is no dearer.

### 5.8 What a server owes a stranger's packets, and who a player is

The architecture says nothing of it. Milestone 4's server is for players its host trusts, on a
LAN or behind a port the host forwards. It still listens on an open port. In D167's manner,
this is what it defends and what it does not.

**Defended.**

- *Its memory.* A server keeps no state for an address before that address returns a cookie.
  The cookie is an HMAC-SHA-256 of the address and a coarse time, under a key the server draws
  at its start, and is checked without state. It is computed through `hmac` 0.12.1, which
  takes the `digest` 0.10 and `sha2` 0.10 the lock already holds and adds `subtle` alone.
  `hmac` 0.13 asks for `digest` 0.11 and is not taken.
- *Amplification.* Before the cookie returns, a server sends nothing larger than the datagram
  it answers. `Handshake` alone is 24 bytes, less than a cookie's reply, so a client's first
  datagram is padded to that reply's size and a shorter one is dropped unanswered. An address
  that has returned its cookie is sent state at its budget's rate, which it asked for.
- *A forged source.* The server's accept carries a connection token of 64 random bits, and every
  later datagram of the connection carries it, both ways. A datagram from a connection's
  address without its token changes nothing and is counted. That stops a sender who cannot read
  the path from injecting an input or a disconnect. It stops no one who can read it.
- *One address taking every seat.* A server caps its connections in all, which is section 9.7's join
  cap, and for one address. The second is a deployment parameter, four by default. The caps count
  keys: two live connections of one key count as one, so a player whose link dropped takes its seat
  back on a full server, and a connect whose key is live from another address is refused for its own
  address if that is full and never for the server's cap. An address is an IPv4 address whole,
  mapped into IPv6 or not, or the first 64 bits of an IPv6 one. A connect is refused as well while
  the server remembers four ended connections for each one its address may hold, sixteen at the
  default, each for sixteen seconds, so that one address cannot make and end connections without
  limit. That bound holds for 64 addresses at the default and no more: the server remembers 1,024
  ended connections of all addresses together, and 65 addresses that take turns are each forgotten
  before they count. D200's addendum accepts it, since a server that refused connects while the list
  was full would let whoever fills it keep every other address out. The sixteen are an address's
  together, so a neighbour that connects and leaves can spend them and keep out a player of that
  address who dropped. A host whose players share an address behind a NAT raises the cap, which
  raises both bounds. `net-32` sets it to thirty-two, since every bot is on the loopback address,
  and prints it (decision 5.17).
- *Hostile bytes.* The parsers are required to hold under any input: none may panic, read past
  its datagram or allocate beyond a named cap. A panic aborts the server, so one datagram that
  panics a parser ends every player's session. This is a requirement on code not yet written,
  and both libraries of decision 5.7 published flaws of exactly this kind in 2026. The caps
  are named constants of `lactose-net-host`: the fragments of a message, the bytes a
  connection may hold in reassembly, the messages in flight, and the time a partial message is
  kept.
- *Hostile inputs.* Inputs are validated as `lactose-input` already validates every received
  image.

Randomness is the operating system's, through `getrandom`, and is a parameter of both ends. The
binaries pass the system's source and a recorded test a seeded one, so `session`'s hash of
every datagram stays a function of its seeds.

**How the parsers are held.** `net-wire` owes a harness that mutates valid datagrams by a seed
and by their structure: lengths, counts, fragment indices, truncations, two datagrams spliced.
It is an ordinary test on the pinned toolchain, with a fixed count on every pull request and a
larger one nightly. It runs in the test profile, where arithmetic overflow panics, and in
release, which is what ships and where overflow wraps. Every input that ever failed joins the
corpus CI replays. No reviewer's role fits a parser under attack: `reviewer-concurrency` reads
shared memory and `unsafe`. So the first review of `net-transport` and of `net-wire` each has a
second `reviewer`, briefed as the parsers' attacker and as nothing else. Its brief asks four
things: hostile bytes sent at every entry a datagram reaches; a read of every arithmetic
operation, cast, index, slice, `unwrap` and `expect` on a value that came off the wire; a named
cap for every allocation the wire sizes; and seeds of its own run through the harness.

**Not defended, and said so.** Nothing is encrypted. A join names a player key, 128 random bits
the client keeps in its profile and sends in clear after the cookie. Knowing the key is being
the player, for as long as the server holds that player's seat. `PlayerId` stays the session's.
Anyone who can read the path, on the same network or along the route, reads the traffic, the
token and the key, and can then speak as that player. There is no password, no account and no
ban, and no defence against a client that cheats within its inputs beyond the server's authority
over the simulation. A new row holds these open, decided before a build leaves the owner's
machines. No document states a guard as met until it is.

What would change it: an encrypted backend, which moves the token and the key out of the
clear and leaves the rest of the row open.

**Who a player is, and what becomes of a character.** The earlier drafts had the server map the
key to the player's rows in its save, so that a return another day was the same player. The
project review showed that nothing can carry that (decision 5.15). A session applier is given a
`PlayerId`, an identity for one session (`crates/core/src/id.rs`), and a `Join` carries a region
and nothing else. A save holds no session state (section 15.3). And no lane gives the server
binary a save: it writes a journal. D118 leaves the choice to the game. Its applier spawns the
player's entity, or re-claims one the game keeps across saves, found by a persistent component
of the game's. Milestone 4's game keeps none. A character here holds a position and nothing a
player earned, so this plan takes D118's first course and withdraws the return another day.

- *A leave.* The player's `Leave` enters the next frame, and `net-scene`'s applier despawns the
  character.
- *A timeout.* The transport reports the connection timed out, by a timeout `net-facade` names
  and sets longer than the five seconds a cut-off client resyncs after (section 1). The server
  puts the same `Leave` in the next frame. Until then the character moves by substituted input
  (section 9.2).
- *A reconnect.* The key names a seat only while the server holds one for it. A connection that
  presents the key of a held seat takes that seat, its `PlayerId` and its character. The old
  connection ends in that moment, with its input queue, its clock, its handles and its
  `ClientInterest`. Its end is no leave and no timeout: no `Leave` enters a frame for it, then
  or when its timeout would have passed. Its client is sent the reason, and a client told that
  its seat was taken does not reconnect by itself. The new connection is answered as a join is,
  with `JoinAccepted` and a full frame by decision 5.2's sequence, and without a `Join`. So no
  session event enters the tick, and the journal holds none for it. Readiness does enter the
  tick. The new connection has acknowledged nothing, so the server withdraws the player's
  readiness through the frame, as at a resync (decision 5.9), and the character stands until the
  new client acknowledges. Its input is substituted until the new connection's first samples
  arrive. The table from a key to a seat is `lactose-app`'s, outside the boundary, and a leave
  or a timeout removes the entry. After that the key names no one, and a client that presents it
  joins as a new player.
- *Two live clients with one key.* The later takes the seat and the earlier is told. The earlier
  does not come back by itself, so the two do not trade the seat without end. A person who
  starts the earlier again by hand takes the seat back, at the price of a full frame each time,
  and that is theirs to stop: a server of milestone 4 is for players its host trusts. The reason
  travels as the old connection's last datagrams, sent a number of times `net-facade` names, and
  nothing acknowledges it. A client that heard none of them sees a drop and reconnects, takes
  the seat back, and the other is told in its turn. The trade ends at the first reason that is
  heard.
- *A crash, or a stop.* The server binary of milestone 4 writes no save, so its next start is a
  new world and every player in it a new player.
- *A start from a save.* The library can start a world from a save (`Start::Loaded`), and a save
  taken with players joined holds their characters as rows no one claims, since a claim is not
  saved. Every player joins again (section 15.3) and is given a new character. A `Server`-world
  system of `net-scene` despawns a character no player claims, in the first tick its region is
  simulated, so none stands doubled.

So `session-design` covers `lactose-app` and `lactose-sim`, and not `lactose-persist`: the
container gains no map from a key to a region, and its format version stays. A `Join` carries no
digest of the key either. A journal replays on the build that wrote it, so its byte form
reserves nothing for milestone 5. `net-scene`'s applier is written against the session's
contract, and so the lane needs `session-design` (section 3).

**What a player sees, and the owner's ruling.** The pass after the project review left one
sentence for the owner: "When a player leaves, or drops for longer than the timeout, their
character is removed from the world, and when they come back they start again as a new
character, where a new player starts." The coordinator asked on 24 December 2026, "When a player
leaves the server, or loses connection for too long, what should happen to their character?",
and the owner answered "Start fresh", the option this plan recommended (section 9). The question
also said that a player who reconnects quickly gets the same character back, so the reconnect
inside the timeout is something the owner was told. Nothing of a player is kept between visits
at milestone 4. A character whose player has dropped is not gone at once: it stands in the
world, and moves by substituted input, until the timeout removes it.

What would change it: the owner wanting a character found where it was left. That is a server
binary that saves and starts from its save, a lane of seven runs; a digest of the key in a
journaled `Join`, 128 bits of its SHA-256 and never the key, since a journal and a save are
files a host shares; a fourth round in `net-scene`, whose third is in the floor already, and a
third in `server-net`, two runs each; and the region a return joins in, which the server must
know before the kept row's region is loaded and which nothing here designs. That is at least
eleven runs on the floor and about 25 expected at milestone 2's ratio, with where a return joins
still to be designed. The owner was told about eleven beside the plan's expected count of about
410, a floor set against an expected count. The coordinator corrects that in words, and the
ruling stands on what the option is. A new row holds the option for milestone 5, with the first
state a player keeps.

### 5.9 The journal and the hold

The journal's bytes, writer, reader and replay driver are `session-design`'s to shape and
`journal`'s to build. `cargo xtask session replay <journal> <packs>` builds the server binary
and runs it with a `replay` argument, which runs the driver and compares every tick's hash: a
journal is replayed by the binary that wrote it, which holds its `Game` and whose features the
gate covers (D201). The driver is `journal`'s; the binary's argument and the command are
`server-bin`'s. The project review changed this decision in two places and added two rules
(decision 5.15).

**The journal is numbered segment files, each written once.** The third draft had the writer
append a tick's frame through `lactose-io`. `lactose-io` writes a file one way, `Io::replace`,
whole and atomically (`crates/io/src/io.rs`), and its README leaves an appending writer, with a
sync and rename story of its own, to the first caller that wants one. Milestone 4 does not want
one. The writer gathers the frames of a fixed number of ticks off the tick and hands them to
`Io::replace` on the IO pool as one file. So `lactose-io` gains nothing, and a journal on disk
never ends inside a frame. A reader takes a journal to end before its first missing number: one
segment's replace may fail with a later one written, and what lies past that gap is not read.
Each segment carries its session's identity, which the header holds and `session-design` says
the source of. A segment of another session ends the journal, as a missing one does. After a
second run into one directory the first run's higher numbers are still there, and a reader that
refused the journal for them would lose it. A clean stop writes the last segment short. A write
that fails goes to the error policy, which logs it as it logs a failed save; the writer hands
over no later segment, and the server runs on. A process that aborts loses the ticks not yet in
a whole segment. A segment is sixty ticks unless `session-design` finds a reason for another
number. Criterion 2's journal is of a session that ended and loses nothing. What would change
it: a need to read the last ticks before an abort, which is an appending writer in `lactose-io`
and a change to D130's facade.

**Readiness is a field of `TickInput`, keyed by player and region.** The third draft made it
`SessionEvent::Ready { region }` and ruled a field out. That is reversed. `TickInput::sessions`
holds one event a player a tick (`crates/sim/src/input.rs`), by D118's rule that every keyed
field is a map. A client readies several regions in one tick, at a join and whenever the
reliable channel delivers a burst after a loss, and a `Ready` in that map could displace the
same player's `Leave`. So readiness is a map of its own, from a player and a region to ready or
withdrawn, applied after the sessions, so that a `Leave` in the same tick takes the player out
first. It is journaled as every field is (section 14, row 104). The server's `app` sets an entry
at a client's `ClientReady` and withdraws it when the region leaves that client's relevance, at
a resync, and when a new connection takes the player's seat (decision 5.8), which is
`ClientInterest::ready`'s rule carried through the frame. What a world keeps of it is session
state, like a claim: not saved, not hashed, and recorded by a checkpoint. Rules out
`SessionEvent::Ready`. `session-design` says which worlds hold at all, so that the headless
binary and the tests recorded before `hold` move no stream.

**Two session rules are `session-design`'s to state and `journal`'s to build.** A `Leave` that
finds a held join cancels it and also reaches the applier, where a `Leave` that finds no row
does nothing. Today it stops at the held join (`crates/sim/src/region.rs`, `apply_sessions`), so
a player who had a row and then a second join held keeps the row, claimed and anchored, with no
one behind it. And a checkpoint records every `ClaimedBy`, `StreamingAnchor` and
`StreamingTarget` row. `Journal::players` holds one row a player, so a target, or a row that
inherited its claim, is lost at a replay from a checkpoint. The other course, a recorder that
refuses a checkpoint while such a row exists, refuses for a reason its caller cannot see, and is
not taken. `net-scene`'s applier adds a rule of the game's: it fails a `Join` for a player who
has a character, so no player has two.

### 5.10 The server's regions

`StreamBudget::ONE_ANCHOR` is one anchor's number (D194). A server with thirty-two anchors needs
its own two numbers, and `server-regions` sets them from its measure: what each resident region
costs a server, and what a step that takes a region in or lets one go costs it (row 319).

As built, a tick may let any number of regions go. Row 321's readings are a client's, on the
null device over `field-500k`: a border's longest step, which lets five or six regions go, read
4.2 to 5.7 ms where the cores ran at about 3.0 GHz, and 10.2 to 14.0 ms as built in a process
that was not idle. The figure that decides is `server-regions`' own: the median time a server's
step spends letting six regions of `field-500k` go, on the quiet M1, with no device and no
extract, and the most regions one tick let go with thirty-two anchors. At or under 4 ms for the
worst tick's count, a quarter of the tick, no bound is built and row 321 closes on the figure.
Over 4 ms, a tick lets go of at most one region, as a step takes in one (D194), in ascending
`RegionId`. That is inside the boundary and moves every recorded stream that unloads two regions
in a tick, so the lane merges alone.

The third draft would have briefed the lane at seven runs if milestone 3's record showed an
unload under a millisecond for `region-cycle`'s region of 100,000 rows. The record has read it
(`docs/results/region-cycle-apple-m1-2026-12-24.md`, row 288): the step that lets that region
go takes 39.2 ms at the median and 47.0 ms at the worst, and the step that applies it 200 ms.
So the bound stays in the lane's scope and the lane is briefed at nine runs, as section 3
counts it. That figure is one region's, on a headless world with one anchor. The figure that
decides, six regions of `field-500k` on a server, is still the lane's own.

The lanes read it on 28 December 2026 (row 321), after lane `region-walk`. At the server's own
pace six regions take 10.9 ms at the median in a world of 36 regions and 12.4 in one of 120: the
foreground task role of decision 5.1 did not keep those steps on a performance core at its full
clock. On one kept busy they take 2.2 and 2.7 ms. The worst tick's count is not six: it is 7 on
the routes, which is the seed's and the lowest of 200, others reaching 17; 25 as a lone player
leaves; and 144 as all leave at once, and those last two pass 4 ms on a busy core too.

So the bound is built, by lane `region-release`, which merged alone. It bounds the count and
promises no time. The worst tick's count is one, and the grid's 144 regions leave in 144 ticks. At
the server's own pace the step that lets one go takes 3.8 ms at the median in the world of 36 and
6.0 in the one of 120, which is over 4 ms still; on a busy core 1.0 and 1.9. Most of the larger is
the driver's look at every loaded region's hold after an unload, and not the unload (row 321).

What would change it: a region of a server's content whose own unload passes a tick.

### 5.11 What is cut, and what is re-gated

- **The overload ladder's climb, and `decimate`, go to milestone 5.** No criterion reads the
  ladder, and the criterion's tick is read with the ladder idle. Its second rung decimates
  non-player systems, which the game brings. Milestone 4 builds the two deployment parameters
  section 9.7 names, the activation radius and the join cap. What would change it: a tick's P99
  over 12 ms in `net-32`, which brings the ladder back before the exit.
- **The claim policy and the sleep-state rule are decided here and built at milestone 5, and the
  solver's lever is built here.** D124 says `net`'s policy at milestone 4 claims a thrown object
  with its throw, releases it once it rests or touches an unclaimed body, and never claims a body in
  contact with another dynamic one. Two facts move the build. `walkers` holds nothing a player can
  claim, and no criterion reads a claimed body. And a policy is a `#[system]`, which section 8.1
  gives to a `[boundary]` crate or a crate of `[lint_file_carriers]` whatever it writes (D152).
  `lactose-net` is neither, so a boundary crate or the game declares it. `ClaimedBy` itself is
  declared `derived`: it is not saved, hashed or replicated (`crates/ecs/src/region.rs`). A claim
  still decides the keys of what its player's systems spawn and which rows a prediction world steps,
  so one written between ticks and not journaled would part a replay from its recording. The
  mechanism is built here. A claim is a `ClaimedBy` row (`crates/ecs/src/region.rs`), the gather
  states each claim to the packer (decision 5.17), `net-pack` sends a claimed entity whole (row
  101), and the re-based spike's scripted claim systems are its first callers. `predict-claims`'
  spike named what departs the solver's history and read a claimed body's sleep state. Decision 5.16
  sets the lever, the sleep-state rule, the policy's rules, two players at one crate among them, and
  the crate that declares the policy, which is `game-sim`. The lever is built in milestone 4, since
  the dynamic capsule needs it (lane `pair-order`). Milestone 5 builds the rest with the first
  interaction two players share. Rows 112 and 114 are re-gated in that shape, row 113 keeps a part
  at 4, and a new row carries the policy.
- **Player profile portability goes to milestone 5.** Milestone 4's server keeps nothing of a
  player past its leave (decision 5.8), so it has nothing to carry yet. Once a player's state is
  rows in one server's save (section 2, "Server-owned"), carrying them to another host needs a
  proof of who the player is, which decision 5.8 does not build.
- **A shown server with clients is not built,** so the gather is not split from extract (row
  232). The server binary shows nothing.
- **Lag compensation's history and the input sample's schema version 2 go to milestone 5,** with
  the first system that asks for a past pose. Section 22's row for milestone 4 does not name
  them.
- **Hot reload over the wire stays with `watch`, at milestone 5.** D170's addendum says
  milestone 4 would open the client's half again. No program mounts a pack after its start yet.
- **Row 102 goes to milestone 5,** on its own condition: before a game predicts an owner's
  despawn or region move.
- **No facade is planned for milestone 5's crates.**

### 5.12 What milestone 3's record settled, and what waits on its exit

The record is on main at `2337c537`: `scene-500k`, `scene-frame`, `region-cycle` and `memory-m3`
on the M1 at the measurement commit `40a579d7`, and the rows read against them. It changed this
plan in four places and no criterion's reading in any.

- **A region's unload is read, and `server-regions` is briefed at nine runs** (decision 5.10).
- **The renderer's report of a light bin's overflow is a lane, `bin-report`.** D194 says that
  under 256 lights a bin held up to 160 where it keeps 31, "so the next plan asks the renderer
  for a report of a bin's overflow". The record read the same counts again: 2,496, 8 and 2,496
  bins past 31 at `scene-500k`'s three stations. So row 298 is gated 4, and
  `crates/renderer/README.md` lists the report as not built and asked of this plan. The third
  draft did not carry it, since the row's gate then named 3. It is a counter the binning adds to
  and a word of the region's report: a small lane with `reviewer-gpu`, six runs. No criterion of
  milestone 4 reads it, and this milestone's own frames cannot pass a bin, since `walkers` holds
  sixteen lights. The reason to build it is D194's, of 23 December 2026, and nothing since has
  changed it: a frame may be handed 256 lights, a bin lights its pixels by the first 31, and
  nothing tells the caller. The owner approved the lane on 24 December 2026, its six runs inside
  the floor, which was then 177 (section 9).
- **Rows 137 and 288 keep a part at 4,** and section 2 says which lane holds each. The record
  put the load call of a region's collision at 24.2 ms at the most, longer than a frame, on a
  `Background` worker. No tick waits on it. It delays its own region, so `net-solo` counts the
  holds a lap meets.
- **The laptop's readings went to milestone 5** in rows 137, 139, 269, 286, 288, 291 and 301
  (D197). None was this plan's. Row 286 also names the first lane whose scene fills a pool
  with two contents, if that comes first. No lane of this plan does: each of its worlds runs
  one content, `walkers` or `field-500k`. Row 139 sends a zstd pack and a loop that cancels
  loads to milestone 5 as well, and this plan asks neither of any lane.

The owner ruled on the M1's gate on 24 December 2026, at step 8 of that exit: MoltenVK leaves it
and KosmicKrisp stays. Its record is on main at `9f771d19`, D154's addendum of 24 December 2026.
The addendum of 19 November 2026 had held both drivers in the gate. Three things follow here.

- **No lane is built for a `VkDevice` lost under MoltenVK.** D195 owed this plan a lane of
  about eight runs if MoltenVK stayed, and says that if it leaves "none of it is built there".
  The loss, `wait_timeline`'s mend and the drop of a lost device wait for the first driver a
  test can lose a `VkDevice` on, a PC's, at milestone 5. Row 202 named 4 on MoltenVK staying,
  and section 6 replaces its gate cell.
- **The Vulkan step still runs under MoltenVK, by hand, where a merge changes what MoltenVK
  alone catches.** The earlier addendum kept both drivers because each catches a removed
  barrier the other misses: MoltenVK the one on a pass's local read, by its pixels, and
  KosmicKrisp the one between two dispatches. So the ruling carries a condition, which section
  3 states as a rule: the run before the merge of a lane that changes `lactose-rhi-vulkan`,
  `lactose-render-graph`, or a pass or a barrier that `lactose-renderer` or `lactose-terrain`
  records. Of this plan's lanes it touches `bin-report` alone.
- **`bin-report` changes the tool's gate, inside its six runs.** `cargo xtask gpu` with no
  `--driver` gates on one constant, `MACOS_GATE` in `tools/xtask/src/vulkan.rs`, which holds
  both drivers. `main.rs` reads it for the gate, and two unit tests assert the pair.
  `tools/xtask/README.md` states the gate in its command table and in "GPU runs", and its note
  on what is run by hand on the M1 gains the MoltenVK run. That is the whole change, in files
  the report does not touch, and `reviewer-gpu` is on the lane already. One thing the lane is
  told: `measure.rs` reads the same constant, in `drivers` and `backends`, for the drivers a
  measurement runs under. Those stay both. The ruling is on the gate, and `gpu-cost` and
  `rhi-conformance` name a file for each driver. So the measurements get a list of their own.
  The change is the lane's first commit, so that the gate the lane runs at its merge is the
  gate as ruled. It puts `bin-report` under section 3's rule on `tools/xtask/src`. What would
  change it: the first review finding that the change reaches past the constant, into what a
  measurement runs under or into a CI job. It is then a small lane of its own, five runs,
  before `bin-report`.

What waited on that exit, which closed on 24 December 2026 at `41d672de` with neither in it:

| What | Where | On one side | On the other |
|---|---|---|---|
| A criterion ruled "not met" with another lane | The exit's steps 6 and 7 | That lane runs first, on the track its crate is on, and its runs are added there | Nothing |
| A restatement recorded as a decision before this plan's two | The exit's step 7. Step 8's ruling took no number: it is an addendum to D154 | It takes D198, and this plan's entries move up by one | Nothing |

No lane started before the exit closed, so none started on a side a ruling then reversed.

### 5.13 The ring's depth

Section 9.4 derives the ring's depth from the frame's re-simulation budget over the measured
cost of a tick, and the budget has no figure (row 169). `predict-budget` sets it from a figure of
its own: the whole client's frame in `net-solo`, less its re-simulation, at the 99th percentile
on the quiet M1. The budget is half of what that leaves of 16.67 ms, and 5 ms at most. The depth
is the budget over the client's running median of a re-simulated tick, sixty at most. The half
held back is for the tail, which row 169 reads at up to three and a half times the median. Row
169's multiplication gives the measure of it: nine ticks of the thrown scene need 4.1 to 4.2 ms
at the medians.

What would change it: a derived depth under twenty on the traversal, which is less than a
250 ms round trip and its jitter window need. The lane reports it and a planner's decision
follows, three runs.

### 5.14 The order

The network is built from the wire up and meets `lactose-app` once. The spike's stand-ins are
deleted by `client-worlds`, in the change that re-bases its scenes, so the exit leaves no second
packer in the tree. `predict-claims`' spike reads the spike before that change, and `pair-order`
changes the solver under it before that change too, so the scenes are re-based once, on the order of
pairs they will run on. `sour-arch` is first on its track because every later lane merges under it.

### 5.15 What the project review moved

A project review read what milestone 4 builds on, at the owner's choice at step 7 of milestone
3's exit, and reported on 24 December 2026: twenty-one findings, none refuted, four serious. Its
table and its findings are the coordinator's files and are in no tree. They are a model's
output, so each finding was read here against the lines it names before a sentence was rested on
it, and section 8 says which were not. Two were contradictions between this plan and a merged
contract, and the plan settles them. Two showed decision 5.9 wrong, and the decision is changed
here and left to no lane. The rest are owed by lanes, each with a test that section 3 names. The
review of this pass found three without one, and section 3 now names them: the rules of a
journal's segments in `journal`, the distance a resync sets a player back in `client-worlds`,
and a `Leave` beside a readiness entry in `hold`.

| Finding | What it found | Where it went |
|---|---|---|
| 1, 16 | A journal holds nothing of what its world was built with, and a replay needs a store | Decision 5.3. `session-design`, `journal`, `session-ci` |
| 2 | A `Leave` for a player with a row and a held join leaves the row | Decision 5.9. `session-design`, `journal` |
| 3 | A checkpoint keeps one row a player | Decision 5.9. `session-design`, `journal` |
| 4, 15 | `SessionEvent::Ready` would share a map of one event a player a tick | Decision 5.9, reversed. `session-design`, `hold` |
| 5, 8 | Nothing carries an identity from a join to a save | Decision 5.8, changed. `net-scene`, `server-net`, `server-bin`; a new row |
| 6, 14 | Release at the streaming radius, against section 9.7 | Decision 5.2. Revision 3.6; `net-scene` |
| 7 | No defect | Nothing |
| 9 | `lactose-io` has no appending writer | Decision 5.9, changed. `journal` |
| 10 | `lactose-app`'s texts on a load are of before D175, and a saved section that cannot load reaches no source of the policy | `save-paths` |
| 11 | `ContainerHeader::schema_hash`'s doc | Lane `client-fold`, outside this plan |
| 12 | A load that ended is not tried again, and a held join keeps it requested | Below. `server-net`, `save-paths`; a new row |
| 13 | A border whose neighbour the server has not loaded | Revision 3.6; `net-scene`, `hold` |
| 17 | A client frame of several ticks folds once | Lane `client-fold` for today's client; `client-worlds` for the replicated world |
| 18 | A change whose lookup answers `Pending` is dropped, and the packer does not wait | Decision 5.2's sequence. `net-facade`, `net-pack`, `session-design`, `client-worlds` |
| 19 | `ClientInterest::ready` is kept by no one | `net-facade`, `hold` |
| 20 | A missing slot is the only statement of a claim, and the buffer has no size | `net-facade`, `net-pack`, `net-client` |
| 21 | A resync sets a moving player back by the frame's age | Decision 5.4. `client-worlds` |

`client-fold` is a small lane the coordinator started from main, outside this plan, and it
merged on 24 December 2026 (main at `2865c66c`). It mends finding 17 in today's client, with
finding 11 and the sentence of `crates/app/README.md` that finding 16 shows wrong. It is counted
on no track and in no total here.

**A load that ended is not tried again at milestone 4.** The rule of D175's driver stands: a
request that ended is asked for again only when its region leaves the ring and enters it again
(`crates/app/README.md`, "Streaming"). The review showed the case that rule has no way out of. A
join held in such a region is an anchor there, so the region never leaves the ring and the join
waits for good. So `server-net` ends that join: a `Leave` for its player in the next frame, and
its client told why. The join's anchor then leaves the ring, the request is cancelled, and the
next join asks again. The driver gains a query of a request's state, so that a join into a
region whose load has ended, and which another anchor keeps in the ring, is ended too. A player
who walks beside such a region is stopped at its border by `net-scene`'s rule. The driver itself
retries nothing. What ends a load here is a damaged section or an asset no pack holds, and a
second try changes neither. A new row carries the retry to milestone 5: under thirty-two routes
that cover the grid no region leaves the ring, so a region that failed once is missing for the
session.

**What it did not move.** No criterion's reading changed in the pass. The order of the lanes did
not change. `net-scene` gained a third round, and the floor was then 179 (section 3). One thing
a player sees changed, and the owner ruled on it on 24 December 2026 (decision 5.8, section 9).

**The reviews of the answers.** Decision 5.2 states its rules and their reasons, and the drafts
it has been through are kept here. The pass (`266bbfe3`) answered finding 18 by keeping a join's
full frame on the server until the client had acknowledged its regions. Its review, with one
blocking finding, three serious and five minor, all of the text, showed that such a join never
ends, since a receiver stages nothing before its full frame, and the answer to it (`2c94562c`)
has the client hold the frame. The same answer said what a reconnect does to the old connection
(decision 5.8), wrote in the owner's ruling on a player who leaves (section 9), and made one
criterion's reading exact: a client with worlds is converged when it has applied its full frame.
It moved no lane's count and no order. A whole client's load of its regions was inside criterion
1(c)'s 2 s already, and now follows the frame. That review proposed another mend: the receiver
stages region changes alone while a full frame is awaited, the worlds step on them, and
`JoinAccepted`'s tick parts from the frame's. That restates the receiver's rule, `JoinAccepted`,
`ResyncRequest` and `StagedFrame::full`, which `lactose-predict` and the models are written
against. It also leaves a frame on the server that waits on a client's load, and needs a bound
to end the wait. The hold restates one bullet of the packer's rule and two sentences of
`Client`'s frame, and the review's mend was not taken.

The review of that answer accepted the hold and showed three of its edges open, with four
smaller findings. A region whose bundle or load is refused asked for a resync without end. An
entity that left a region between its document and its opening stayed on the client, or had its
region's load refused. And criterion 3 did not count a resync. Decisions 5.2, 5.4 and 5.9
answered all seven in the next pass (`a10fff23`). The second moved a count: `net-facade` gained
a third round, and the floor is 181 (section 3). The third makes criterion 3's reading stricter,
and the owner is told (section 9). The review also noted that row 191 sent a region's relevance
with a digest no lane could check, and decision 5.2 sends none.

In that pass this plan found a sum of its own wrong, which neither review had asked about. No
draft had counted the documents a full frame carries, and for the crowd's region they are as
many bytes as its spawns. Decision 5.2 now counts them, has the reliable channel compress its
messages, and has `net-facade` read the frame's size before it fixes its form. Until that
reading, that a join's frame fits its budget is an estimate.

The review of `a10fff23` asked for changes of text alone, and they are the fourth pass. It ran a
model of its own of the merged packer, receiver, fold and hook with decision 5.2's four rules,
and found two gaps in the rules of a set, each of which left a ghost. A set that ended at its
region's leave forgot an entity that an earlier opening had passed to it. And a resident that
left just after the opening was sent a tombstone under a handle the client did not hold yet. It
also showed the case left open wider than this plan had it, and reached with no slow store. Its
texts are in decision 5.2 as it wrote them, and under them its model ended with no ghost. Two
smaller findings changed how the frame's size is put: the plan counts on 50 kB and holds nothing
to it, and the repeat is built only if it takes a tenth off the compressed frame. One of its
notes is taken as well: a load refused for an entity the client still holds elsewhere does not
count against its region. The pass moved no lane's count, since the wire's tombstone by key and
the models' load were `net-facade`'s already.

### 5.16 The solver across a join, a resync and a border, and who may claim a body

This is D203, the decision `predict-claims`' spike brought due, in its second text. The first
rebuilt every world's solver at a period, and fell to its review and to a trial of four rounds,
`pair-order-spike`, whose branch merges nothing. The figures here are that trial's, from its four
reports and its branch's head, unless another source is named. Each is a count of corrections in one
process, a function of its seeds, and no timing. The sizes and the bursts are from the trial's logs,
read again after this text's review. A log prints the ticks of a run's first eighty corrections and
the sizes of its first forty. A size is how far the two ends' predicted bodies were apart before the
correction, in tolerances: the largest of translation, rotation, linear velocity and angular
velocity, each as a multiple of its default tolerance, 2 mm, 0.002 of a quaternion's component,
2 cm/s and 0.02 rad/s (`crates/predict/src/compare.rs`). The log prints the multiple and not which
of the four it was. A burst is a run of corrections with no gap over 300 ticks.

**What departs.** The pinned Rapier keeps state that no row carries and no full frame sends. The
trial read from the bytes of the two ends which of it reaches a count.

- *The order of a pair.* The broad phase hands a step's new pairs over in the order of its tree and
  puts the collider it found first in each. Both follow the colliders' places in the arena, which
  hands a freed place out again last freed first. A server's world took its bodies in the order its
  session brought them, and a client built from a full frame binds every region before any body. So
  one pair is the capsule and then the ground on one end, and the ground and then the capsule on the
  other. The narrow phase keeps a contact's memory, its impulses and its points, by matching each
  new point to an old one within 2 cm in the first collider's frame. With the capsule first almost
  every point of a moving capsule matches, and the memory lives as long as the contact. A correction
  writes rows and gives back no impulse, so the two ends stay apart by what each remembers, and a
  landing or a new triangle multiplies that past the tolerance.
- *The solver colours.* `NarrowPhase::remove_collider` leaves the colours of a removed collider's
  pairs taken on the bodies it touched. That does not reach the capsule on the terrain. It reaches
  thrown sets: one joined at tick 3,001 counts 669 with the pairs ordered and the colours left, and
  2 with both mended. The 669 was read under the trial's first rule, the lower key first whatever
  stands, and never under the final one; the 2 is the same under both. The fifth pass gave "63 with
  it and 63 without" as the colours' figure on the capsule. That was the second review's run of the
  colours and the free places mended together, and the colours alone were never read there.
- *The broad phase's count of its own steps.* It changes no count, alone or beside the others, and
  nothing is done about it.

**What was read.** The trial drew 136 runs from one seed before the first run of its last build, and
dropped none. Each is the capsule on `walkers`' terrain for 36,000 ticks from a join or a resync. A
cell is the most corrections in any run, then the runs that counted ten or more.

| Kind | Runs | Nothing | The pair order | A rebuild every 300 ticks (runs read) | Contacts cold every tick for a claimed body (runs read) |
|---|---|---|---|---|---|
| The terrain at 4 m/s: joins, resyncs, 1% loss, backwards, other hops | 88 | 807, 85 | 7, 0 | 6, 0 (23) | 3, 0 (16) |
| A pace that changes | 8 | 1,067, 7 | 6, 0 | 6, 0 (8) | not read |
| A walk at 1 m/s | 8 | 1,065, 8 | 26, 4 | 42, 3 (8) | 1, 0 (8) |
| A join pressed along a static box | 8 | 727, 8 | 50, 5 | 2, 0 (8) | 1, 0 (8) |
| Pushed crates | 8 | 6,850, 8 | 132, 4 | 30, 2 (8) | 10, 1 (8) |
| The clock script, eight seeds with a stall and eight without | 16 | 665, 8 | 32, 3 | 2, 0 (2, neither with a stall); the three stalls that miss, cut 400 ticks after the stall in runs apart, read 25, 34 and 5 | not read |
| At rest: 23 arrangements of stacks, walls and heaps, 6,000 ticks | 23 | none moves | none moves | a stack of ten moves 6.5 mm a period, and one of fifteen falls | 17 fall when every body is claimed |

Four notes on the table. The pressed joins are weaker than the rest: the eight first drawn read
nothing, since the probe stood the capsule against its first post, and they were run again with the
boxes changed after the other results were seen. The three stalls at 20 to 32 are substituted input
and no finding about the solver: the server holds the last steering input while it substitutes for
those the stall lost, an offset that is there even in the air, and every one of those corrections
falls within 400 ticks of its stall. The rebuild reads the same three at 25, 34 and 5, so it mends
nothing there, and its 2 in the table is of two clocks without a stall. `net-input` owes the
estimator's proof (decision 5.4). All eight runs under loss corrected at the ticks of their lossless
joins, so 1% loss tested little. And on the three kinds the pair order misses, the rebuild counts
fewer. Summed over each kind's eight runs, the pair order and then the rebuild: the slow walk 109
and 82, the pressed join 187 and 13, the crates 279 and 57.

**The lever is the pair's order.** A patch of sixteen changed lines in `broad_phase_bvh/update.rs`
of the vendored Rapier sorts a step's new pairs by their two colliders' `user_data` and puts the
lower first in each. The file holds no `unsafe`. The adapter writes a collider's key there, with one
bit set for a collider the solver moves. So what stands is first in a pair whatever the two keys
are, and two movers go by key. Standing is no `RigidBody` row, a region's mesh, or a body whose row
says fixed. A frozen body does not stand, since it moves again. The order of a pair is then a
function of the rows on both ends. Nothing is sent, nothing is agreed, and nothing happens at a
period.

It holds the route because of the 2 cm. With the ground first a contact is remembered in the
ground's frame. At 4 m/s the capsule moves 6.7 cm a tick over the ground, so almost no point
matches, almost every tick starts cold on both ends, and one correction leaves them within 1e-13 of
each other. The trial read 11 of 200 steps within 2 cm with the ground first and 84 of 194 with the
capsule first. Within 1e-13 is not equal. Motion over the terrain spreads what a correction leaves
about tenfold in 95 ticks, by the trial's third report, and the review of this text read one join's
bytes unequal on 35,991 of 36,000 ticks after its two corrections. The lever keeps the two ends
inside the tolerance and does not make them equal. And 2 cm a tick is 1.2 m/s at sixty ticks a
second. The trial read steady paces of 1 and 4 m/s and a pace that changes, and none between, so a
brisk walk near that limit is unread. Lane `pair-order` adds the walk at 2 m/s to its lists.

It costs nothing the trial could measure. Nothing at rest moves: 23 of 23 arrangements at 0.000 mm,
none awake, none fallen, as with nothing. A heap of 100 and a wall of 80 held awake for 36,000
ticks do not move, and the step's median over them showed no cost above the noise in two turns of
three, on a machine that was not quiet. The bytes are equal in both layouts and with one and four
workers. In the spike's claim scenes it changes nothing against main, an approach at 206 and 52 and
a claim at 1,089 and 267, and thrown sets read 3, 2 and 2 at three joins where nothing reads 124,
662 and 637. With the sixteen lines main carries the patch is 32 changed lines of section 8.2's
fifty, and `cargo xtask vendor` passes it.

**No rebuild at a period, though it counts fewer on what is left.** The fifth pass's lever was a
rebuild of every world's solver from its rows every 300 ticks. It is not taken. The reason is what
it does to bodies at rest, and it stands here beside what the rebuild does better, which this pass's
first text left out.

- *What it does better.* On the route the two are alike: at most 6 in the 23 runs read under the
  rebuild, at most 7 in 88 under the pair order. On each kind the pair order misses, the rebuild
  counts fewer. It holds the join pressed along a static, at most 2 in eight runs against 50 with
  five runs at ten or more. Pushed crates read 30 with two runs at ten or more, against 132 with
  four. The slow walk reads 42 with three runs, against 26 with four, and the lower sum, 82 against
  109. Thrown sets that overlap read 172 and 98, against 939 and 835. And it needs no patch of the
  library and no ruling.
- *It moves what rests, and that is why it is not taken.* A rebuild is a cold start for every
  contact. A straight stack of ten moves 6.5 mm a period, one of fifteen is down inside a thousand
  ticks, ten crates each set 5 cm over the one below stand without it and fall with it, and every
  body is awake for 31 to 38 ticks of each 300. So its default for every world could only be never,
  and it is a lever for a world that holds nothing at rest. `walkers` is such a world and a game is
  not: milestone 5's slice holds physics objects (section 22). A lever built for the test world
  alone leaves the cause in every world a player will stand in, and a world that cannot turn the
  rebuild on reads as with nothing, up to 807. The pair order moves nothing at rest and is on in
  every world.
- *It does not make the two ends equal.* The fifth pass claimed that for it. Each end rebuilds from
  its own rows, which prediction leaves apart inside the tolerance. A world saved and loaded was
  unequal to the one that went on at 901 of 901 ticks after the rebuild, with bodies in contact, and
  the capsule's two ends differed on 1,793 to 4,989 ticks of a run, where the fifth pass said 280 to
  700. The pair order does not make them equal either. So this tells the two levers apart in
  nothing. It takes from the rebuild the one thing that was claimed for it alone.
- *It builds only as a call of the backend's.* The reload's path through the sync shows a game the
  rebuild: contact events repeat, `Teleported` is lost and a kinematic body's `Velocity` jumps. The
  form its review left is one defaulted method of `PhysicsBackend`, which amends a frozen facade,
  with a period in `PhysicsConfig`, in the journal's header and in what a client must agree with its
  server.
- *What it costs.* In that form a rebuild's tick costs about 0.27 ms more than a plain one at 288
  walkers that touch nothing, 0.38 ms at 500 and 1.4 ms at 2,000, one tick in 300. Those are its
  first review's probe: 0.63 to 0.90 ms, 0.91 to 1.29 ms and 3.92 to 5.35 ms for the whole physics
  tick, and a steering figure. As the fifth pass wrote it, through the reload, it added about 0.9 ms
  at 288 and 1.4 ms at 500, where that pass said 0.2 and 0.33. The pair order showed no cost above
  the noise.

Whether the stacks are reason enough is a judgment, and it is this: the two levers differ by degree
on what is left, where both still miss a slow walk and pushed crates in some runs, and by kind at
rest, where one may be on in every world and the other in none that a game ships. On milestone 4's
own test the rebuild is no worse, since `walkers` holds no stack. The owner's first question says so
(section 9).

The two were never run together on the three kinds. That a rebuild beside the pair order would add
the join pressed along a static, 2 against 50, and something on the crates, is inferred from the
runs of each alone. No world of milestone 4 holds a static box or a crate. So `PhysicsConfig` gains
no period,
`lactose-physics-api` is not amended, the journal's header records none, the handshake has none to
compare, and `net-32` reports no rebuild ticks. The fifth pass's sentences on five periods read at
one join, on a second route's 11 corrections and on a correction eight ticks after a rebuild go with
the lever; its review found a wrong figure in each.

**The patch stands on a ruling that is the owner's.** Section 8.2 admits a patch that "fixes a
defect of the pinned version: inside the boundary, a route that breaks a rule of this section, such
as a transcendental from the platform library; anywhere, a defect that blocks a milestone criterion;
never a feature, an optimisation or an API change". Every other term of the rule is met: sixteen
lines, 32 of fifty in all, one file with no `unsafe`, no dependency, each change marked. Whether an
order that follows the arena's history is a defect is not this plan's to say. The fifth pass assumed
it was none, and its review said the plan should put the question and not answer it. Section 9 puts
it, and the two cases follow.

*For.* Section 8.2 says "Chunk index, row index, worker index and task order are never semantic
keys", and section 2 has every ordering rule use a `StableKey`. A place in Rapier's arena is an
index of that kind: local to the process, a function of what was created and freed before. The
pinned version orders a pair by it inside the boundary, and the order reaches hashed state, since it
sets the frame a contact's memory is kept in. The rule's own example is of this kind. A
transcendental from the platform library is no fault by its author's lights. It is a defect because
it breaks a rule of section 8.2, so "defect" there is read against this engine's rules and not
against upstream's promise. The second leg holds as well: the order blocks criterion 3, 807 against
fewer than ten, and the one lever that meets the bound with no patch moves what rests. Section 16
accepted the dependence because "the pinned Rapier cannot" canonicalise, and sixteen lines show that
for the order of a pair it can. The change adds no call, no type and no setting. A caller of the
library can see it, since the two colliders of a contact pair come in another order, and what it
sees is a result that is a function of the rows where it was a function of their history.

*Against.* Section 16 has ruled on this already. It says the backend's results are "a function of
the world's row history (D119)" and names "freed arena slots" among what they follow, that bit
equality holds "never the server and a client's prediction world", that the backend does not
canonicalise because "the pinned Rapier cannot", and that the difference "is kept out of the
comparison instead". A property the architecture accepted by name is no defect. A yes makes every
other dependence that section accepts arguable as a defect too: the one awake island, the world-wide
constraint order, the far-away awake bodies. Section 8.2's sentence names four indices, the chunk,
the row, the worker and the task order, which are the ECS's and the executor's own. An arena's place
inside a library is none of them, and Rapier's handles never leave the adapter. Rapier promises
equal results for equal sequences of calls and keeps the promise, so its authors would read the
report as a request. The library stores a collider's `user_data` for its caller and reads it nowhere
to decide anything. The patch has the library read it and order by it. That gives an opaque field a
meaning, which is a change of the library's interface in substance and a feature, and the rule
refuses both by name. A caller can see it, since the two colliders of a contact pair come in another
order. The patch does not meet the criterion it is argued from: criterion 3's words are static
geometry, and a slow walk and a join pressed along a static still miss with it in. Nor is the
criterion blocked without it, since a rebuild that a world asks for passes the same test with no
patch and holds the pressed join besides. And a patch is carried, perhaps for good if upstream
declines it: applied again at every bump and reviewed as a determinism change each time, with 9,636
recorded rows moved once by it and again if it is dropped.

*If the patch is refused.* Section 9's first question has three answers, and two of them keep the
patch. On the third the lane builds the rebuild instead, under a name that says so, in the form
its review left: one defaulted method of `PhysicsBackend`, called out as an amendment of a frozen
facade, about 160 lines in the adapter, a period in `PhysicsConfig` that is zero by default and 300
in `walkers`' session, `net-replay` and `net-solo`, and the period in the journal's header. The
adapter still gives the colours back, since that needs no patch. The lane stays nine runs and keeps
its place. Criterion 3's traversals then read as the table's rebuild column, at most 6 in the 23
runs read. The join pressed along a static is held, 2 at the most. The slow walk and the crates stay
over the bound, in three and in two runs of eight, where the pair order has four and four. Every
stack at rest joins the row of what is owed, since no world that holds one can turn the rebuild on,
and such a world's capsule reads as with nothing. Milestone 5's plan then opens the question again
with a game's stacks in hand.

*If the order is ruled no defect and the patch allowed by name.* That is the second answer. It keeps
the build and changes the record: the owner amends section 8.2 to admit this one patch by name, and
the next such case comes back to the owner. The lane, its proofs and its place are as for a yes. The
sentences of this decision, of D203 and of the verification row that are written for a yes are
written again for it, and their replacements are with this pass's texts, so that either answer
merges with no further pass.

**The colours are the adapter's, and no patch is made for them.** The brief of this pass took the
trial to return the colours inside the patch. The branch does not. Before a collider is removed, the
adapter makes it a sensor and has the narrow phase process that change, and the events of that step
are kept for the tick's report. None of the 32 patched lines is the colours'. Sixteen are the two
patches main carries, six in the joint constraints and ten in the broad phase, and sixteen are the
pair order. So the fifth pass's ruling stands in part: no mend of the colours enters the vendored
copy, since its place is a file that holds `unsafe` and section 8.2 refuses that. What changes is
that the leak is mended all the same, at every removal, so a put-back at a claim or a region's leave
no longer spends a body's colours. The owner reports the leak upstream with no patch behind it, and
the text is the coordinator's.

**Two gaps of the form, and a record owed.** The trial's third report names three things the form
leaves.

- *A kinematic platform goes by key.* A kinematic body does not stand. An unclaimed proxy is
  kinematic on a client and dynamic on the server, a claim changes it in place with its contacts
  kept, and the sync hands the backend the effective body, so the adapter cannot tell a proxy from a
  platform. A capsule on a kinematic platform is then ordered by key, and where the capsule's key is
  the lower its contact is remembered in its own frame, as before the lever. Accepted at milestone
  4: `walkers` holds no kinematic body a character stands on, and a walker of the crowd is no static
  geometry (decision 5.4). Owed at milestone 5. The mend is the sync telling the backend which
  bodies are proxies, an amendment of a frozen facade, and it waits for a world that needs it.
- *A body changed between fixed and dynamic keeps its pairs' order until they part.* The adapter
  updates `user_data` in place, and the pinned version orders a pair when it forms. No world of
  milestone 4 changes a body's type. Owed with the first. The mend removes the collider and puts it
  back, which a game would see as its contacts ending and starting, so it is no change to make
  unasked.
- *`vendor/README.md` does not describe the pair order.* Mended in the lane: section 8.2 asks the
  record of the link, the reason and what drops the patch.

The lane states the two gaps in `crates/physics-rapier/README.md` and holds each by a test of what
happens today, so that a mend turns a test.

**Criterion 3: what is held, and what the record says.** Decision 5.4 has the reading. `net-solo`
and `net-replay` hold both characters at the route's pace, as joined and after a resync. They do not
hold a slow walk or a join pressed along a static, which are static geometry too and miss in some
runs. So the reading is looser than the criterion's words, and the best verdict open at the exit is
"met as restated", by the owner's ruling. `net-replay` reads the capsule's walk at 1 m/s and records
its counts, its bursts and each jump, held to nothing. The record states them beside the criterion,
with lane `pair-order`'s figures for the pressed join beside the trial's (section 7). The owner is
asked now whether the milestone must fix the two cases or the ruling waits for its exit (section 9).

**What is left, and whose.** Three kinds stay over the bound under the pair order: the walk at 1
m/s, the join pressed along a static box, and pushed crates. They share a cause. Where a body moves
under 2 cm a tick in the first collider's frame, a contact's memory survives on both ends, and the
two memories are not equal after a join or a correction. By the trial's fourth round the memory is
two things: the impulses a contact warm-starts from, and the points the narrow phase recycles from
tick to tick. Milestone 5 owns all three kinds, with the two gaps, in one new row of
`docs/verification.md` gated at 5. No lane of this plan builds for them. The candidates known, and
what each would cost:

- *The pair's memory sent with a claimed body's rows.* It is the one candidate that would make the
  two ends equal and not merely alike, and it was never built or run. The bytes are the backend's
  own and opaque to `lactose-net`. By
  the fields of the pinned versions a contact point is 144 bytes and a manifold 56 more,
  unquantised, since equal bytes are the point; nothing has measured them. A capsule on one manifold
  of two points is about 0.35 kB, a third of a state datagram of 1,100 bytes. Sent with a full frame
  alone it mends a join and a resync and no later correction. Sent with every state of a claimed
  body in contact it is a third of that client's default budget. It needs `PhysicsBackend` to export
  and import a body's pairs, an amendment of a frozen facade, and a way to write a pair into the
  narrow phase, which the pinned version does not offer. That is an API change and so no patch, and
  section 8.2 leaves it to a decision on the dependency.
- *Six lines in the narrow phase's pair update,* which would let the adapter drop one pair's memory
  without waking it. The file holds `unsafe`, so the patch rule refuses it. It would mend the sleep
  and the events of the next candidate and not its slide.
- *Contacts started cold every tick for a claimed body.* The trial's fourth round. It holds the
  counts, 1, 1 and 10 at the most. It breaks play. A standing player that never sleeps slides 0.6 to
  1.8 m in ten minutes on a slope or the terrain and a claimed crate 2 to 6 m, no claimed crate
  sleeps, 17 of 23 arrangements fall when every body in them is claimed, and 32 standing capsules
  cost 196 µs a step against 78. Ruled out as it stands.
- *The impulses dropped and the recycled points kept.* Claimed crates sleep again, and the pressed
  join reads 2 in the one run read. The slow walk still reads 11 and 22 in its two, and the player
  still slides. No lever alone.
- *The recycled points dropped and the impulses kept.* Unread, an adapter's change, and the trial's
  own next question. It is not worth a probe for this decision. On the pressed join the impulses
  alone carry the difference, 50 with them and 2 without, so keeping them keeps it. On the slow walk
  the recycled points alone carry it, 11 and 22, and whether the impulses alone would is the one
  thing a probe could add. Either memory alone keeps a difference somewhere, so the candidate cannot
  close the row, and nothing in milestone 4 turns on it. It is the cheapest first probe when
  milestone 5's plan opens the row, one run.
- *A rebuild that a world asks for.* It holds the pressed join. It counts fewer than the pair order
  on pushed crates, 30 with two runs of eight at ten or more, and in sum on the slow walk, where it
  still misses in three runs. It moves what rests, so no world that holds a stack can ask for it,
  and it was never run beside the pair order on these kinds.

**What is left comes in bursts, and its sizes are in the logs.** This pass's first text said that
nobody had measured how large what is left is, gave one run's sizes, and told the slow walk as a
correction every 23 to 37 seconds. All three were wrong. The run, nine corrections at 1.2 to 12
tolerances, was run 117 with contacts started cold every tick, the form this decision rules out.
Every log prints sizes. And the 23 to 37 seconds were 600 s divided by a count. Under the pair
order, the trial's final rule, with the join's own correction left out of the sizes:

| Kind | The runs that miss | When the corrections come | Sizes, in tolerances |
|---|---|---|---|
| A walk at 1 m/s | Four of eight: 25, 20, 26 and 16 | 24 of 25 in two bursts, 12 in 6.3 s and 12 in 8.4 s; 18 of 20 in the first 4.0 s; 10 of 16 in 2.2 s; one run scattered over its ten minutes, 7 of its 26 in 5.3 s | The largest of a run 6.7 to 12.7, the medians 3.4 to 5.2 |
| A join pressed along a static box | Five of eight: 24, 50, 36, 33 and 38 | One burst from the join in each: 23, 50, 36, 32 and 38 corrections in 2.2 to 5.2 s, three in four of them two ticks after the one before. Two runs count one more, 19 and 22 s after the join | The first of a run 1.4 to 11.2. The largest after it 8.2 to 8.5, the medians 4.9 to 5.1 |
| Pushed crates | Four of eight: 50, 19, 132 and 64 | 50 in 3.6 s from the join; 8 in 0.2 s at the join and 11 in 1.3 s, 56 s later; of 132, the 80 whose ticks are printed in 3.5 s; 64 in 2.1 s | The largest of the forty printed 121, 78, 97 and 1.9, and 65 in a run that counts six. The medians 1.3 to 3.0 |

Thirteen tolerances are 2.5 cm if the size was a translation and 25 cm/s if a linear velocity. A
hundred and twenty-one are 24 cm or 2.4 m/s. The log does not say which of the four scalars a size
was, and for crates that tumble it may as well be a rotation or an angular velocity. On the route at
4 m/s, which holds the bound, the 88 runs count 93 corrections after the join's own, with a median
of 2.0. Sixty-six are under ten tolerances, two are 41.9 and one 15.8. The other twenty-four are 227
to 233, each ten ticks after a resync, which is a resync's own correction. A join's own is about 300
at the median on the terrain and about 70 in the slow walk. The rebuild's runs that miss come in
bursts too, of sizes alike: a slow walk's largest 10.4 to 12.3, a crate's 25 and 11.

So what a player would see of what is left is seconds of corrections a tick or two apart, and then
quiet, and not a nudge twice a minute. How that looks is not known. The blend of a correction is
`client-bin`'s and is not built. `Correction` reports how many fields differed and not how far. The
brief of this pass names a `PresentError`, and no type of that name is in the tree. So `net-replay`
records each correction's tick and its jump, the distance the character's present position moves by
it, for every traversal and for the slow walk, and for each run the most corrections in any 300
ticks and the sum of their jumps. `client-bin` sizes its blend for a burst, against those and
against a resync's set-back (decision 5.4), and not for one correction alone. The figures are a new
row, gated at 4.

**Sleep is carried by nothing, and the put-back at a claim is the server's (row 114).** The spike
instrumented the claim on approach. The server's crate is asleep at the claim, and the client's is a
proxy that turns dynamic and awake. Waking it on both ends, or a crate that cannot sleep, leaves
59.8 corrections a minute against 61.4: sleep is the size of that correction and not its count. What
counts is the contact's history. The server taking the body out of its solver and creating it again
from its rows at the claim's tick leaves 24.4, with no byte sent, and the same done on the client
alone changes nothing. Those 24.4 are the claim and the release, one correction each, in a scene
where the server alone decides the claim. So the rule: at the tick a claim is written the server
puts the claimed body back, and no activation state travels. It is for a claim on approach, a body
that touches no dynamic body. For one already in contact with a dynamic body it is worse, 448.8 a
minute against 324.4, and the policy below claims no such body. The spike found that each put-back
left a colour taken on the server, and about 126 of them fill a body's mask. The adapter now gives
the colours back at every removal, so the put-back needs nothing more. By the spike's inspection a
put-back drops the body's joints and wakes what rests on it, and whether a jointed body may be
claimed is decided with the build, at milestone 5.

The trial adds two things. Under the pair order a claimed crate at rest sleeps on both ends, in 60
of 60 looks, so the rule needs no help to let a claimed body rest. And a rule that starts a claimed
body's contacts cold never lets it sleep, in 0 of 60 looks, so no such rule joins this one. The
rule's own figures were read on main's pair order. Milestone 5's build reads them again under the
lever before it builds anything on them.

**The claim policy is the game's, and these are its rules.** It is built at milestone 5 with the
first interaction two players share, in `game-sim`, which is a boundary crate; `lactose-net` is none
and declares no system (decision 5.11). What a claim is for is content: a throw, a thing picked up.
The engine's part is the mechanism, and milestone 4 builds that: a `ClaimedBy` row, a gather that
reads it and states the claims to the packer (decision 5.17), and a claimed entity sent whole (row
101).

1. A claim is written by a system at the tick of the input that asks for it. Nothing writes a claim
   between ticks, so a claim is a function of the journal's inputs and a replay makes it again. In
   the claimant's prediction world the same system predicts the claim at the same tick, by rules 2
   and 3.
2. A player may claim what its own input spawns, from that input's tick. It may claim an unclaimed
   dynamic body that its input acts on with a command or a row write in the same tick, which wakes
   the body on both ends (`crates/physics-api/src/components.rs`, `RigidBody::can_sleep`). D124's
   thrown object, claimed with its throw, is the case.
3. A player may not claim a body another player holds, a body in contact with another dynamic body
   at that tick, or a body that is not dynamic.
4. Two players at one body are settled in the server's world alone, by a system of the policy that
   runs in no prediction world. A client holds no other player's ask to settle, and an exclusive
   system whose worlds include the prediction world must be one of the engine's by name
   (`crates/predict/README.md`, `EXCLUSIVE_SYSTEMS`). The system takes the asks of a tick in
   ascending `PlayerId` from a start the tick rotates, the first holds, and a claim never overwrites
   one. It orders by `PlayerId` and not by the player's key, which is 128 random bits a client
   presents (decision 5.8), so a client would choose its own priority. It rotates, since an order by
   `PlayerId` alone has the earliest joiner win every time. Today the last command of a tick wins
   and nothing reports it (`crates/ecs/src/apply.rs`).
5. A claim refused has no message of its own, and no field names a body's claimant to a client.
   `StagedSpawn::slot` tells a client only whether it holds the body itself
   (`crates/net-api/src/staged.rs`). The frame of the tick sends the loser the body with a slot, and
   the loser's prediction world drops its predicted claim at that frame, one correction.
6. The release is the server's alone: when the body rests, when it touches an unclaimed dynamic
   body, when its player leaves, and when it leaves its claimant's relevance set. A client does not
   predict a release, since rest is solver state its end does not share. It learns of one from the
   frame.

What the rules leave open is the loser who pushes the body anyway. Its capsule meets a proxy it
cannot move where the server's pushes, and it mispredicts for the whole contact, about 770 a minute
in the spike. That is section 9.4's accepted limit, a misprediction against an entity the client
does not predict, and no criterion counts it. Whether a game puts two players at one body is
milestone 5's to decide, with section 9.4's "Later", the forwarding of nearby players' inputs. The
re-based spike's claim systems stay scripted in the test. They are systems of the server's world
alone (`crates/app/tests/spike.rs`, `spike::claims`), so they keep rule 2 and show nothing of a
predicted claim: no system has yet written a claim in a prediction world. Milestone 5's build proves
one before it builds the rest. Nothing else of the policy is needed in milestone 4.

**The lane is `pair-order`, and it waits on the ruling.** `solver-rebuild` becomes `pair-order`,
nine runs, on track S (section 3). The trial's branch merges nothing. Its probe commits fail the
boundary check, clippy and the formatter on their instrumentation, and its last commit, the form
alone over main, is the lane's pattern and not its base.

- *Its proofs are the trial's lists, committed.* The long ones are ignored tests of minutes in
  release, as the spike's probes are, and each asserts what it counts: under ten for the terrain's
  88, the changing pace and the clocks without a stall, and for the stalls, the slow walk, the
  pressed join and the crates the counts the lane's own build gives, reported beside the trial's, so
  that whoever closes milestone 5's row changes a test. Each list prints every correction's tick and
  its size with the scalar it was read on, which the trial's log leaves out. One list is new: the
  capsule's walk at 2 m/s, eight runs, counted and held to nothing, since 2 cm a tick is 1.2 m/s and
  the trial read no steady pace between 1 and 4. The pull request's run holds a short form of one
  join. `client-worlds` re-bases the lists with the spike's scenes and records each count again,
  since the packer under them changes.
- *It moves recorded streams, and says which.* In the trial 9,636 of 20,270 rows moved in 15 of 51
  tests: eleven of the thirteen physics streams, most from tick 1 since `user_data` is in the
  backend's bytes, the two of `a_recorded_join_leave_and_rejoin` and
  `a_shown_world_on_null_hashes_as_the_world_unshown` unmoved, and the world streams of
  `fifty_thrown_bodies_are_recorded` from tick 409, `a_prediction_scene_with_a_rollback` and
  `a_server_scene` from tick 27, and one row of `the_conformance_run`. The lane lists what its own
  build moves. The trial compared on the M1 alone. The lane's push is the first comparison across
  linux-x64, windows-x64 and linux-arm64, in architecture mode (decision 5.6), and it runs SOUR's
  other modes, which the trial did not.
- *It changes measured inputs.* `vendor/` and `crates/physics-rapier` are inputs of every
  measurement that steps a solver (D165). Milestone 4's measurement commit holds the lane. The
  spike's baseline, `spike-net`, is written again in the first quiet window after its merge (row
  164), and `predict-budget` reads `prediction-slot` and `rollback-seven-ticks` after it in any
  case. The result files of milestones 1 to 3 stay figures of their own commits.
- *Where it falls.* It needs nothing of the network. It is next on track S once `net-api-m4`'s fix
  round ends and the ruling is in. If the ruling is not in by then, `session-design` goes first and
  `pair-order` follows it. It merges before `client-worlds` re-bases the scenes, which is the one
  lane that needs it. Where the ruling allows it also merges before `journal`, whose checkpoint
  holds the backend's snapshot, in which `user_data` is a byte of the form, and before `net-scene`
  records its characters, so that each is recorded once, on the order it will run on. If the ruling
  comes later, neither lane waits, and `pair-order` lists their streams among those it moves.

**What waits for milestone 5, by name.**

- *What the pair order leaves:* a slow walk, a join pressed along a static, pushed crates, and the
  two gaps. One row, the candidates above, and the first probe named. Trigger: before a game's
  player walks or pushes a body, which is milestone 5's first interaction.
- *Thrown sets that overlap.* With the pairs ordered and the colours returned they read 939 and 835,
  where nothing reads 1,329 and 1,298 and a rebuild every 300 ticks read 172 and 98. They are
  claimed bodies in contact with each other, which section 9.4 says are corrected until they settle.
  The claim policy's build reads them again.
- *The put-back at a claim,* with the policy and on the same trigger, read under the pair order
  first.
- *A predicted claim.* No system has written one. The policy's build proves it first.
- *A solver-state baseline on the wire.* The spike read 166,999 to 188,887 bytes for fifty bodies,
  61 to 65 kB compressed. Not built. The first candidate above is its small form.

**What would change it.** The owner ruling that the pair's order is no defect and not allowing the
patch by name: the lane builds the rebuild that a world asks for, as above. The owner answering that
milestone 4 must hold the slow walk and the pressed join: the first probe, a planner's decision and
a build of unknown size come into this milestone, before `predict-budget` reads the criterion
(section 9). A ten-minute traversal at the route's pace that counts ten or more with the lever
built, through `lactose-net`, where the trial ran the spike's own packer: the decision is open
again, and a planner's decision follows, three runs. Architecture mode finding the patched order
unequal between two platforms: the lane holds its merge and reports. A world of milestone 4 found to
put a kinematic platform, or a body that changes its type, on a path a criterion reads: that gap is
mended before the exit. A Rapier release that orders its pairs by a caller's key or returns the
colours: read at the bump, as any patch is.

### 5.17 What `net-facade`'s reviews and the lanes after it moved

`net-facade` merged with D200 after four rounds. Its last hand-back lists seventeen corrections to
this plan. The fifth pass was written from the first list and held eight of them. This pass holds
all seventeen, and one of them, the sixteenth, turns round what the fifth pass wrote. Two lanes have
built against the facade since. `net-transport` has merged, on main at `d0c2d1cf`, with an addendum
to D200 that this section follows. `net-api-m4` is in its fix round as this is written, and what
rests on it here is written for either outcome of that round. The hand-backs and reviews are the
coordinator's files and are in no tree; each was read against the lines it names, and
`net-api-m4`'s round may still move a name.

| D200's list | What it found | Where it went |
|---|---|---|
| 1 and 2 | `net-wire` encodes a region's mode, and `net-client` fills the stamp and the stamped failures. `net-api-m4` adds all three | `net-wire` and `net-client` need `net-api-m4` |
| 3 | `net-api-m4` gains `RegionRelevance`'s stamp and mode, the replicated world's hook as a shipped type, the rule for a step that pops several frames, `StagingFrame`'s claims and binds, filled by the gather and kept by `merge`, and the fold's text for modes. The gather reads `ClaimedBy` itself at every gather, since the structural log records nothing for a claim written over another | Row `net-api-m4`, with a test of a claim written over another |
| 4 | A place in the join budget is counted from the request of the frame's cut and given in the order of asking. A connection whose place makes no progress for `UNREPORTED_STALL_SECONDS` is ended. A place held that long and three times its frame's sending time, from the frame's queueing, is given back with the connection kept. A connection's requests are spaced by `RESYNC_SPACING_TICKS`, and an admission's frame and a full gather's neither wait nor count | Rows `net-facade` and `net-pack`, which owes the seven proofs below; decision 5.2, where the sentence on a fifth joiner sent at the default goes: it waits for a place, and a resync's frame takes a place as a join's does, so the swarm's script keeps at most eight frames wanted and not yet delivered at once, resyncs among them |
| 5 | A stamped failure is fed in the frame the receiver staged it with, which is its tick's when the message had arrived by then and the next staged frame's otherwise | Row `client-worlds` |
| 6 | `ClientInterest::ready` is kept as `RegionInterest::is_ready`, a flag beside `open` | Row `net-facade` |
| 7 | The packer's full frame is also a full gather's, for every admitted client, and what does not fit has a fate: a frame over the message's cap is cut again a region fewer, at most `MAX_FULL_FRAME_RECUTS` times and the last time of the player's own region alone; a region whose document does not fit; an entity too large for a datagram, held unnamed and taken back by key | Row `net-pack` |
| 8 | A client whose store fails one region asks again after the admission's frame, and that request is not delayed. One that asks twice within five seconds waits the second time | Row `client-worlds`; decision 5.4 records that wait apart from a resync's stand |
| 9 | The caps count keys: two live connections of one key count as one, and a connect whose key is live from another address is refused for its own address if that is full and never for the server's cap. An address is the first 64 bits of an IPv6 address | Decision 5.8; row `net-transport` |
| 10, the review's C6 | A recorded run must pack at a fixed point of its frame, and be given each region's document a fixed number of ticks after its cut, or what a client is sent is no function of the recording | Rows `server-net` and `session-design` |
| 11, the review's M4 | A join's documents are cut in a tick after the one that applies its session event, so a bound read over "every tick that applies a join" misses the heavy one. The review of D203's first text found the fifth pass silent on it | `server-net` records the tick `cut` returns as a tick that applies a join. Criterion 1(b) and `net-32` read it so (sections 1 and 4) |
| 12, the review's C14 | The network thread's stop and the server end's three parts are shared between threads, and no row named a threaded test or a Miri entry for them | Rows `net-transport` and `net-pack` |
| 13, the review's C8 | What a platform keeps of a wait of a millisecond is measured on macOS alone | Row `net-transport`. As merged, by D200's addendum: `wait` waits in the socket on macOS and sleeps on Linux and on Windows, chosen for those two from their documentation and the standard library's source. Only the two platforms' figures are open, which a unit test prints in CI's log: the coordinator reads them after the push and changes a platform's choice if the other wait is the closer (D200's row on the wait) |
| 14, the review's S5 | A `Mode` or `Assets` change staged behind a `Relevant` that waits for its lookup overtakes it, and a `Mode` behind it is dropped | Row `client-worlds` |
| 15, the review's S6 | `crates/predict/src/hook.rs` pops every due frame and applies each with no look at the later ones, and the rule for it had no lane | `net-api-m4` builds the rule once and both hooks call it (below) |
| 16, the review's B2 | The packer was never told of a claim, nor of the key a predicted spawn was sent under. D200 answers in the gathered frame: `net-pack` reads claims and binds from it and gives them to the interest, and `server-net` passes nothing | Rows `net-pack` and `server-net`, which the fifth pass had written the other way round. Who may claim what is decision 5.16's, and the gather does not rest on it |
| 17 | The suite passes each link under what it says it keeps, UDP and the impaired wrapper as `Unordered` or `Lossy` and the loopback as `Ordered`. The transports written wrong in the facade's tests keep failing it. The caps count keys, and `Impaired::disconnect` hands on what it holds | Row `net-transport` |

**`net-pack`'s proofs for the fourth and the seventh.** For the join budget, seven: places are given
in the order of asking; four connections that report nothing give their places back within the
limit; a client that reports one fragment every nineteen seconds and asks again every five loses
each of its places at the limit, counted from each frame's queueing, keeps its connection and gets
the rest of its frames; the first request after a join is cut at once; a second request inside the
spacing is deferred and not dropped; a connection is sent its state datagrams while its request
waits; and a gather's frame answers a request that waits, at once and uncounted. The proof the row
had, four clients delivered and not yet acknowledged holding no place, is unchanged. For what does
not fit, five: a full frame over the message's cap is cut again a region fewer, and the connection
is ended only when the player's own region alone does not fit; a region whose document does not fit;
an entity too large for a datagram, held unnamed again after each full frame and taken back by key
when it is destroyed; an entity past the cap destroyed while it is unnamed; and one whose region
leaves while it is unnamed.

**What `net-transport` settled for the lanes after it.** The lane built the transports, the
randomness and the network thread, and its build and its reviews named the bounds the facade had
left open. It has merged, no signature moved, and D200's addendum of 25 December 2026 states what it
settled. Each bound is a sentence of a row here.

| What it settled | Why | Where it went |
|---|---|---|
| At most 32 full datagrams leave for one peer in one pump: a state datagram, a message's fragments and a close's repeats together | A socket's receive buffer is the system's default, which the standard library cannot set. It holds 634 full datagrams on macOS, measured, about 93 on Linux by the kernel's sources and at most 54 on Windows by arithmetic. What arrives while it is full is lost without a word | Rows `net-pack`, whose half drains the channel, and `net-wire`, whose sender bounds no burst and whose own tests over a socket send no more. A client's half sends far fewer |
| A connect is refused for its address while the server remembers four ended connections for each one that address may hold, sixteen at the default, each for sixteen seconds. The cap for one address raises both bounds. The bound holds while at most 64 addresses do this at the default, since the server remembers 1,024 ended connections in all: in the review's probe 64 addresses were refused after 1,024 connections, and 65 that took turns made 20,020 with none refused | One address could otherwise make and end connections without limit, each of them two entries for the session and two for the packer. Past 64 addresses the mailboxes grow as fast as the server reads connects, which the addendum accepts, since refusing connects while the list is full would let whoever keeps it full keep every other address out | Decision 5.8, which says where the bound ends; rows `server-bin`, whose parameter it is, `swarm`, which sets it to its count of clients, and `client-bin`, which tells its player that refusal apart from a full server |
| A server answers at most 32 hellos in one poll, and drops and counts the rest | A hello is the dearest datagram a stranger can send. A client says hello again | Row `swarm`: thirty-two bots that dial at once are at the bound, a hello said again is inside its join's time, and `net-32` prints the count. Row `server-bin` prints it at its stop |
| A server that has given 2^32 - 1 connection IDs refuses every connect until it is started again | No ID is given twice | Row `server-bin` logs it once. At a hundred connects a second that is 497 days |

More of the addendum changes no row. An IPv4 address mapped into an IPv6 one is that IPv4 address to
the caps. A datagram the system has no room to send is dropped as a link drops one. A poll reads a
bounded number of datagrams, so under a flood a live peer may be timed out. A server's poll takes
its owner's own closes first, so a client that leaves a full server leaves its seat to the next
dial. Decision 5.8 names the first, and the others are the transport's contract. Two things are open
after the merge, and neither is a lane's. `Wait` waits in the socket on macOS and sleeps on Linux
and on Windows already, and only those two platforms' figures are unread. And the suite, which
gained a burst, a second live dial of one key and a dial after the newest connection ended, has
passed on macOS; `net-host` freezes on its run on Linux and on Windows, in CI after the push. The
coordinator reads both. Which of the network thread's proofs `net-pack` repeats over `ServerNetwork`
and `net-client` over `ClientNetwork` is listed in `crates/net/README.md`, and their rows in section
3 name them.

**The count of bytes is `net-wire`'s to add, in `lactose-core`.** `net-transport`'s mutation harness
counts a parse's allocations through `lactose_core::TagStats`, which holds live bytes, live
allocations and allocations in all. Its second review found what that cannot see: a room that is
freed before the parse returns, and a room that grows in place, since a realloc is counted as no
allocation. The transport's parser allocates nothing, so the harness holds it whole. `net-wire`'s
parsers allocate: a reassembly's room, a decompressed message. Decision 5.8's requirement is that
none allocates beyond a named cap, and a count of allocations does not show that. So `net-wire` adds
one counter to `TagStats`, the bytes a tag has asked for in all, an allocation's size and a
realloc's growth, and its harness bounds each parse by it. The crossing is one file,
`crates/core/src/alloc.rs`, and the lane's brief names it (section 20). It adds no `unsafe` and one
relaxed add to a call that has three. A counting allocator local to the harness is ruled out: it is
an `unsafe impl`, and the harness forbids `unsafe` as its crate does. What would change it: the
added counter shown in a measurement of the allocator, and then a counting wrapper type in
`lactose-core` that the harness alone installs.

**What `net-api-m4` settled for the lanes after it.** The lane built the mode, the stamp, the claims
and binds of a gathered frame, the stamped failures' field, the replicated world's hook and the step
rule, and its review's three findings are in its fix round. Two gaps are its consumers'. Nothing in
`lactose-app` fills `TickInput::failures` from `StagedFrame::failures` yet, and `ReplicatedHook`
takes a reporter its caller logs from: both are `client-worlds`', the second only if the hook still
takes one at the lane's merge, since its review recommends giving `lactose-net-api` the logging
facade in `crate-tiers.toml` instead. And a `Mode` or an `Assets` change must be sent behind its
region's document, since the fold drops a `Mode` for a region that is not loaded: that is
`net-pack`'s. A merged frame may also state a claim that one gather would leave out, which costs the
packer's interest nothing.

**The hook's rule is `net-api-m4`'s, in both hooks.** `crates/predict/src/hook.rs` popped every due
frame and applied each with no look at the later ones. The review's trigger is a full frame, its
region's leave, and the region's return from a newer document. With a frame a step the entity is
gone. With all three due in one step it still stood, 36 ticks and a reconciliation later, and a
replay applied the same frames of its slot and left the same ghost. D200's rule answers it: a hook
pops every due frame before it applies any, and leaves out an entry that a later frame of the step
unmakes. The replicated world's hook needs the same rule, and `net-api-m4` builds that hook. So one
lane built the rule once, as a function over a step's frames in `lactose-net-api`, which
`lactose-predict` already depends on, and both hooks call it. It crosses `lactose-predict` for one
file, and is a lane of seven where it was a small lane of five. The fifth pass named what would
change it, the rule shown to need the predictor's ring. The lane built it without the ring, so
nothing splits.

**Nothing else moved.** The seventeen and the lanes' settlements are sentences of rows already
sized, but for `net-api-m4`'s two runs. `net-pack` takes the most of them, seven proofs of the join
budget and the fates of what does not fit, and stays the lane most likely to pass its floor.

### 5.18 How often a client is told of a remote entity, and how far behind it is drawn (D204)

`net-pack` read its packer over `walkers` with thirty-two players at the default budget. Every state
datagram was full, and a client was told a walker's transform once in 1.9 seconds. No criterion
words an interval and none fails. The design does: the buffer interpolates only between two states
that bracket the sampling time, and as built a character near the player is interpolated in 3% of
frames. The receiver and the client's frame would be built and shown over steps of two metres. The
figures below were read by the decision's two reviews on a rough build of the rule over the packer,
with a character of 630 bytes for the player's own: the waits over a steady link, and the shares of
frames over a link of 50 ms each way with up to a tick more on each datagram and one in a hundred
lost. `net-rate` reads them again.

**Two components leave an unclaimed entity's updates.** `Velocity` and `AnimParams` are 645 of a
datagram's 1,092 bytes with their rows' heads. No client reads either of an entity it has not
claimed: a proxy's velocity is its sweep's (`crates/physics-api/README.md`, "Bodies"), and
`anim::advance` runs over claimed rows alone (`crates/anim/README.md`). `PackerConfig` names the
components and `Server`'s configuration gives them. A whole send carries them still: a spawn, a full
frame, the send after a move between regions or a change of claim, and every send of a claimed
entity. So criterion 1(a)'s equality at the full frame holds as it is worded. A walker's update
falls from 207 bytes to 78 while it walks and 41 while it stands, and a datagram names thirteen
entities where it named 4.6.

**The packer weighs distance in metres.** An unclaimed entity within 8 m of the player's own entity
weighs 128, one within 32 m 12, and any other what its region weighs today. Section 9.3 already
fills a packet "by priority (distance and staleness)". Read, in ticks between two transforms of one
entity, within 8 m, within 32 m, beyond, and for the player's own: 4.0, 37, 110 and 8.0 with three
characters within 8 m; 6.0, 52, 153 and 12 with sixteen; 8.0, 76, 224 and 16 with thirty-one. A near
entity is in every second datagram at best. With the components left out and no weight by metres
every entity waits 56 ticks, and with the weights alone a near one waits 9.5.

**The buffer is sampled three send intervals in the past,** six ticks, where section 9.3 said about
two, and that sentence is amended. Two intervals are the near wait itself. Read, a near character is
interpolated at a delay of four ticks in 95% of frames with three near, 83% with eight and 66% with
sixteen, and 18% and 42% of the last two's steps are drawn uneven, at under half or over one and a
half of their length. At six ticks the three are 99%, 98% and 97% with one step in a hundred uneven,
and thirty-one near are 74% with a third uneven. Six ticks draws a remote character 33 ms older than
four. The player's own character is not delayed. Section 9.5's cap of 250 ms then covers a round
trip of 150 ms, where D36 says 200, and this plan reads its criteria under 100 ms. Eight ticks would
leave 117 ms.

**Six ticks behind the mean transit.** The shares hold where the frame samples six ticks behind the
server time of the states then arriving, as a mean over the datagrams' transits. Behind the least
transit sixteen near are 75%. `net-input` lends that time as `ClientSession::received_time`, which
is the estimate's server time less half its round trip with the fraction kept, and promises that
`server_tick` and `round_trip()` mean what that arithmetic needs. `client-bin` samples at it less
six ticks, and never at the newest staged tick less a constant, which stalls at a loss.

**A remote character is posed in the state its sample names, at the sample's phase.**
`lactose-presentation` posed a remote row at its newest received state, so the pose stepped at the
rate the entity is told and led its root by up to the delay. `remote-pose` poses a row sampled as
interpolated or as held from the row with its phase and what the phase is of replaced by the
sample's (D204, with its addendum). It does not fall back to the newest row at a transition or at
its blend's end: that was read on a model to lead by up to six ticks and skip back in 17% of a
walker's frames. `net-client` pushes a state too
for a phase row that arrives with no transform, so that a character that stands is interpolated, and
`server-net` builds the wire's form with its phase from the start, since the protocol hash covers
the form. The crates' READMEs promised a remote phase for this milestone and no lane owned it.

**A character's update is two rows.** The shares are of an update of a transform and an animation
state, 78 bytes. Sixteen bytes more on each other character bring sixteen near from 97% to 85%. So
`net-scene`'s character carries no third replicated row that changes every tick, or names it for the
packer's list. A lane that adds one later reads, before it merges, the update's bytes by component,
`net-rate`'s bound for sixteen near with the row added, and the share interpolated at six ticks.

**Nothing of the wire changes,** so `net-client` builds the receiver as `net-facade` has it, with
one sentence more, and `net-input` builds the clock with one function more. No source of
`lactose-net-host` changes; its README's rule for what a packet carries gains one clause and its
texts on the delay say three, which is why this is a decision. The default budget stays: twice it is
16.9 Mbit/s for thirty-two clients and needs section 9.3's send rate changed, and it was read to buy
the gathering beyond sixteen and half the step further off. Relevance stays: the crowd's region is
within two cells of every cell, so every client holds the crowd, which is the session's shape and no
game's.

**What it leaves.** Everything beyond 8 m still moves in steps: 0.65 m to 1.3 m for a walker and
2.5 m to 5.1 m for a running character within 32 m, and three times that beyond it. Of a gathering
of thirty-one within 8 m a character is interpolated in 74% of frames. A remote character's phase
stands for one gap at a change of state and at its blend's end. Three rows at 5 carry what would
cure or cheapen it: a sample taken behind each slot's own gap, a smaller record, and a claimed
entity that is not sent whole each time. The first review read the smaller record over a steady
link: a head of 7 bytes has thirty-one near interpolated in every frame at six ticks, where this
decision has three in four there. It is a change to the wire and is not made before `net-client`.

**The lanes are `net-rate` and `remote-pose`, small, five runs each.** `net-rate` needs `net-pack`
and `server-net` needs it. It is no fix round of `net-pack`, since it is a new rule and owes a first
review. `remote-pose` needs nothing and `client-bin` needs it. The order over two build slots is in
the text under the table of tracks.

**The hold.** The packer counts its waits by distance, `server-bin` prints them and `net-32`'s
result file holds them. Of the waits within 8 m that ended while at most sixteen entities stood
there, at most 5% are over 6 ticks. `client-bin` prints the share of its remote characters it
interpolated and held, which the second review's link reads at 97% with sixteen near. A hold that
fails is stated at the exit and fails no criterion.

## 6. Text for the coordinator (exact)

Every OLD below occurs exactly once in its file at `2337c537` and on main at `2865c66c`, and no
NEW is in either tree. Revision 3.6's entry is D198 and the plan's is D199, the next two free
numbers in both. All of it is documents. It is applied in one step, after milestone 3's exit has
closed. The owner's answers and rulings of 24 December 2026 are written in. Each took the
recommended option, so the texts the third draft gave for the other answers are gone, and so are
the texts this section held for MoltenVK staying in the M1's gate and for carrying `bin-report`.
The project review's pass is written in as well (decision 5.15): two replacements in section
9.7, one sentence of section 9.1's NEW, bullets of both entries, two new rows and the gate cell
of the row on player portability. So is the answer to that pass's review: a clause of section
22's NEW on a client with worlds, D199's bullets on what converged is, on a seat, on readiness,
on the journal, on a region's opening and on the region policy, three sentences of its
"Replaced", and the owner's ruling on a player who leaves. And so is the answer to the review of
that answer: a clause of section 22's NEW on a resync, D199's bullets on a full frame, on a
correction, on the journal, on a region's opening and on the plan's size, a clause of what the
owner was told, one sentence more of its "Replaced", on D129, and one new row. It changes no
OLD. The answer to the review after that changes three of D199's bullets, on a full frame, on a
region's opening and on what would change it, and no OLD.

**What could still have changed these texts.** Two things, both of milestone 3's exit, which
closed at `41d672de` with neither: its record is an addendum to D197, and it amended nothing of
the architecture. Each OLD was counted again there, once each, before it was replaced.

- *A decision recorded before these two.* A restatement at the exit's step 7 may be entered in
  the decisions log first. It takes D198 and each of these moves up by one. The ruling of step 8
  took no number: it is an addendum to D154. If a number is taken, the numbers change in the two
  entries' titles, in D198's "writes in D199" and D199's "beyond D198's amendments", in the NEW
  of the status, of sections 8.3 and 9.1, of section 9.7, twice, of section 22, twice, and of
  the table's row 5, and in every row text below that cites D199. Outside section 6 this plan
  names D199 in section 3, decision 5.2, section 8 and section 9, and D198 in decision 5.12.
- *An amendment of the architecture by that exit.* Three OLD blocks sit in sentences a
  restatement of a milestone 3 criterion could touch: the status's second, section 22's "the row
  that carries each of the others." and the table's row 5. They are read again against the file
  if the exit amends it. The other nine are in sentences that exit does not read.

A third was the owner wanting a character found where it was left. The owner ruled on 24
December 2026 that it is not kept (section 9). So D199's bullet on a player, the new row "A
returning player" and the gate cell of "Player portability between hosts" stand as written.

One amendment has been made. Main at `9f771d19` holds the coordinator's document pass of 24
December 2026, which changed section 22's "in a recorded session whose region holds each kind of
overlay record." to end "each kind of overlay record an unload writes (D129)." and nothing else
of the file. No OLD and no NEW below holds that sentence. The nearest OLD, "the row that carries
each of the others.", closes the paragraph after it. Each OLD was counted in main's file: once
each, and no NEW is in it. Main at `2865c66c` adds the merge of lane `client-fold`. It changes
no line of `docs/architecture.md` or `CLAUDE.md`. In the decisions log it changes a sentence of
D131 on a client's pacer and one of D175 on a journal's replay, and in `docs/verification.md` a
clause of row 104. No text below quotes any of the three. The sentences of D131 and D175 that
D199 replaces are others, and stand on main as they were.

Row 202's gate cell is replaced below on the ruling that took MoltenVK out of the M1's gate.
Main at `9f771d19` records the ruling, as D154's addendum of 24 December 2026, and leaves the
cell as it was, so the replacement stands.

### Architecture revision 3.6

Eleven replacements in `docs/architecture.md` and one line of `CLAUDE.md`. `CLAUDE.md` is the
owner's file: its line is proposed here and applied only on the owner's approval. The marker is
one unit: the status, section 8.1's "At revision 3.5" and `CLAUDE.md`'s marker line are applied
together or not at all. The second replacement of section 9.7, on movement across a border,
writes in a rule that `net-scene` builds. It stands apart from the first, and may wait for that
lane's merge if the coordinator would have the rule merge with its code.

**The status.** OLD:

~~~
Status: design baseline, revision 3.5, after three adversarial reviews and an editorial pass;
~~~

NEW:

~~~
Status: design baseline, revision 3.6, after three adversarial reviews and an editorial pass;
~~~

OLD:

~~~
D155) and how milestone 3's criteria are read (D170). Every section is a decision,
~~~

NEW:

~~~
D155) and how milestone 3's criteria are read (D170); revision 3.6 writes in how milestone 4's
criteria are read, the transport and what a server is exposed to (D199). Every section is a
decision,
~~~

**Section 8.1.** OLD:

~~~
Inside: the `[boundary]` list in `crate-tiers.toml`, which is authoritative. At revision 3.5
~~~

NEW:

~~~
Inside: the `[boundary]` list in `crate-tiers.toml`, which is authoritative. At revision 3.6
~~~

**Section 8.3.** OLD:

~~~
capacity; the rest of the matrix and architecture mode run nightly, and architecture mode
moves to every PR from milestone 4. The Haswell-masked run gates milestone 4 as well, wired
under an emulator that hides every CPU feature newer than the x86-64-v3 baseline. Until then
~~~

NEW:

~~~
capacity; the rest of the matrix runs nightly. From milestone 4 a pull request also runs
architecture mode over those modes' baseline: linux-x64 against windows-x64 and against
aarch64, on a hosted linux-arm64 runner (D199). The nightly compares macos-arm64 as well. The
development Mac's run at every merge is compared with that push's linux-x64 file, so every
merge has an aarch64 comparison whether or not a hosted runner was given a machine. The
Haswell-masked run gates milestone 4 and runs nightly, wired under an emulator that hides
every CPU feature newer than the x86-64-v3 baseline. Until then
~~~

**Section 9.1.** OLD:

~~~
Section 9.7 gives the capacity model.
~~~

NEW:

~~~
Section 9.7 gives the capacity model.

The transport is the engine's own, over UDP datagrams of at most 1,200 bytes, with a reliable
ordered channel beside the unreliable one, behind `net-host`'s `Transport` (D199). A server
keeps no state for an address before that address has returned a cookie, a keyed MAC the server
checks without state, and until the cookie returns it answers no datagram with a larger one.
Every later datagram of a connection carries a token the server drew at random, so a sender who
cannot read the path cannot speak for a player. A server caps the connections it holds in all
and for one address. Its parsers are required to hold under any input: none may panic, read
past its datagram or allocate beyond a named cap. That is a requirement and no proof, and a
panic aborts the server (section 5.1). That is what a server owes at milestone 4, whose players
are people its host trusts. Nothing is encrypted and no account exists. A join names a player
key the client keeps. While the server holds that player's seat, knowing the key is being the
player, and anyone who can read the path can read it. A server of milestone 4 keeps nothing
of a player past its leave. An encrypted session is a second transport, from a library
reviewed outside the project, and never the engine's own protocol. It, and what else a server
that strangers may join owes, is a row of `docs/verification.md`, decided before a build
leaves the owner's machines.
~~~

**Section 9.7, the release radius.** OLD:

~~~
  region is released only outside a release radius larger than the streaming radius, so a
  player on a border does not thrash the ring.
~~~

NEW:

~~~
  region is released only outside a release radius of at least the streaming radius (D118). A
  larger one is the hysteresis that keeps a player on a border from thrashing the ring. A
  deployment that sets the two equal has none, and a row's region must then not follow a
  position that rests on a border (D199).
~~~

**Section 9.7, movement across a border.** OLD:

~~~
- **Cross-boundary movement.** An entity entering a `Frozen` or unloaded region is frozen at
  the boundary and becomes part of that region's state; its body is a fixed collider until the
  region activates.
~~~

NEW:

~~~
- **Cross-boundary movement.** An entity entering a `Frozen` region is frozen at the boundary
  and becomes part of that region's state; its body is a fixed collider until the region
  activates. A region within the streaming radius is requested and may not be loaded yet
  (D175, D194). A move into a region that is not loaded is not made, and the game holds the
  entity at the border, row and position both, until the region loads (D199).
~~~

**Section 20.** OLD:

~~~
  Miri, loom, the full SOUR matrix and architecture mode run nightly. Bare-metal performance
~~~

NEW:

~~~
  Miri, loom and the full SOUR matrix run nightly, and architecture mode on every pull request
  from milestone 4 (section 8.3). Bare-metal performance
~~~

**Section 22.** OLD:

~~~
the row that carries each of the others.
~~~

NEW:

~~~
the row that carries each of the others.

Milestone 4's criteria are read as follows (D199). The session is one cooked world, `walkers`:
sixteen regions of cooked terrain, its 256 walkers, and a character for each player that joins,
a kinematic capsule its input moves over the terrain's collision. Its link gives a round trip of
100 ms, loses one datagram in a hundred, jitters by less than a tick and reorders within a
frame. A simulated client is `net`'s client end with no world: it performs the handshake, sends
a scripted player's inputs, decodes and acknowledges what it is sent, and by its script asks
for a resync, reports an asset failure and shifts its pace. It steps and predicts nothing, so
it shows what a server pays for clients that behave and not what thirty-two whole clients would
ask of it. Thirty-two of them run in a second process beside the server binary, on an Apple M1.
Two rules void a run, each for one verdict only, so that a slow server cannot void its own
miss. A run that passed while a bot sent more than one packet in a hundred over a tick late is
no reading. A run that missed while the swarm took more than one performance core's time is no
reading. A void run's figures are kept, and a miss among them is the owner's to rule on and is
never called not read. The server tick is the wall time from a tick's start to the end of its
last pass, the gather. Over a ten-minute session its 99th percentile is held to 16 ms, and so
is every tick that applies a join or a leave. One such tick over the bound has the session run
again, if its excess is no more than the time the run records the server's threads as ready
and without a core; a second, in either run and for whatever cause, is the miss. The plan's
own hold is 9 ms for the tick less its step. A joining client is
converged when it has staged the full frame of its join, and one with worlds when it has also
applied it, with the regions it names loaded: within 2 s on its own clock in that run, and
within 120 ticks in a recorded session of thirty-two client ends in one process. There its
replicated rows are compared with the server's rows of the frame's tick, passed through the
wire's quantiser where the wire quantises them and exact everywhere else, the player's own
character among the exact. A recorded server session is the server binary's journal, written on
a hosted linux-x64 runner, which is an x86-64 host at the pinned baseline, and replayed from
its start on aarch64, on a hosted runner and on the M1, with the world hash equal at every
tick. Solo traversal is one whole client, both worlds, crossing region borders of the terrain
for ten minutes, once as the kinematic character and once as a dynamic capsule that rests by
the solver's contacts. A correction is a reconciliation that re-simulates, counted from the
tick the join's full frame is applied, and a resync after the join counts as one whether or not
it re-simulates: fewer than ten for each character, in two processes on the M1, and in a replay
in one process whose count is a function of its seeds and the same on every platform.

No x86 machine is at hand for milestone 4 (D197, D199). The server tick and a join on an x86-64
machine are not read in it and are carried to milestone 5, and neither is called met. A hosted
runner's figures are recorded as a runner's and held to no budget.
~~~

**Section 22, the table's row 5.** OLD:

~~~
Milestone 3's criteria on a discrete GPU, carried (D197). |
~~~

NEW:

~~~
Milestone 3's criteria on a discrete GPU, carried (D197). Milestone 4's server tick and a join on an x86-64 machine, carried (D199). |
~~~

**Section 22.1.** OLD:

~~~
| Player profile portability between hosts | 4 |
~~~

NEW:

~~~
| Player profile portability between hosts | 5 |
~~~

**`CLAUDE.md`.** OLD:

~~~
Revision marker: architecture 3.5.
~~~

NEW:

~~~
Revision marker: architecture 3.6.
~~~

`CLAUDE.md`'s rule "a pull request runs workers mode and one layout capacity, nightly runs the
rest" gains architecture mode in `sour-arch`'s merge, not here, and on the owner's approval.

### Decision entry: revision 3.6

```
**D198. Architecture revision 3.6: how milestone 4's criteria are read, the transport, what a server defends and what it does not, the release radius and a border whose region is not loaded, and architecture mode's legs on a pull request** (§8.1, §8.3, §9.1, §9.7, §20, §22, §22.1, `CLAUDE.md`, `docs/plans/milestone-4.md`)
- Why: at `2337c537` section 22 gave milestone 4 three proofs and named no world, no link, no
  statistic for the tick, no meaning for "converged" or "a correction", and no machine. Section
  9 named no transport and said nothing of what a server is exposed to. Section 9.7 asked more
  of the release radius than D118 does, and gave an entity that enters an unloaded region a rule
  nothing built. Section 8.3 moved architecture mode to every pull request without saying which
  platforms a pull request compares, while hosted macOS runners were on some days given no
  machine. Milestone 4's lanes read those sentences. This entry writes in D199 where it touches
  them.
  - *The marker moves with the status and section 8.1's sentence, as one unit.*
  - *Section 8.3 names a hosted linux-arm64 runner as the pull request's aarch64 leg.* The host
    offers one to public repositories as a standard runner. The job's first run is the proof
    that the pinned toolchain builds there, and the development Mac's comparison holds every
    merge without it.
  - *Section 9.1 says what a server defends and what it does not,* in D167's manner, and that
    an encrypted session is never the engine's own protocol.
  - *Section 9.7 gives the release radius as D118 does: at least the streaming radius.* It said
    larger. The build check asks at least equal, and milestone 4's session sets the two equal,
    since on a grid of four by four a larger one releases nothing. With no gap, a row's region
    does not follow a position that rests on a border.
  - *Section 9.7 no longer freezes an entity into a region that is not loaded.* Nothing built
    that. A region within the streaming radius is requested and may be late (D175, D194), a move
    into a region that is not loaded is not made, and the game holds the entity at the border
    until the region loads.
- Driven by: `docs/plans/milestone-4.md`, section 6; D118, D153, D167, D175, D194, D197.
- Replaced: section 8.3's "architecture mode moves to every PR from milestone 4", by the legs;
  section 9.7's release radius "larger than the streaming radius", by at least it; section 9.7's
  entity frozen at the boundary of an unloaded region as part of that region's state, by the
  game's hold at the border; section 20's "architecture mode run nightly"; section 22.1's player
  profile portability at milestone 4.
```

### Decision entry: the plan's rulings

```
**D199. The milestone 4 plan: how its criteria are read, what a simulated client is, which machine proves each, the transport, what a server defends, who a player is, where the claim policy is built, the order the network is built in, and what is re-gated** (§5.1, §8.3, §9, §14, §15.3, §15.5, §19, §20, §22, §22.1, `docs/plans/milestone-4.md`)
- Why: section 22 gives milestone 4 three proofs. The Apple M1 is the only machine at hand. At
  `2337c537` `lactose-net` and the server binary do not exist, the packer and the receiver are
  models in tests, `Client` is the prediction world alone and the journal has no bytes.
  - *A simulated client is `net`'s client end with no world, and thirty-two run in a second
    process.* It sends every kind of message a client sends, by a script, and steps and predicts
    nothing. Thirty-two whole clients do not fit on an M1 beside a server whose tick is
    measured; one whole client joins beside thirty-one bots, recorded. Nothing is claimed of
    which cores run the swarm. What a client's state converges to is shown in ticks, by a
    recorded session of thirty-two client ends with replicated worlds in one process. Rules
    out a smaller swarm passed as the criterion.
  - *Two figures of the swarm void a run, each for one verdict only.* A bot's send lateness
    voids a run that passed, and the swarm's performance-core time a run that missed, so a slow
    server cannot void its own miss. A void run's figures are kept. A miss in one goes to the
    owner, and a measurement that ends with no reading and a miss is "not met" with its case
    named, never "not read".
  - *The session is `walkers`. The tick is held to 16 ms at its 99th percentile over all ticks,
    and at every tick that applies a join or a leave.* A percentile alone could pass with every
    join's tick over the bound. The gather is in the join's own tick, so no later tick is held.
    One held tick over the bound has the session run again, if its excess is within the
    process's runnable time for that tick less the run's median; that figure sums over threads
    and bounds a tick's delay from above, so it can refute a pause and not prove one, and the
    repeat is the proof. A second held tick over the bound, in either run and for whatever
    cause, is the miss. The owner's answer of 24 December 2026.
  - *The tick less its step is held to 9 ms, as the plan's own mark.* The session's step is
    light; 9 ms leaves a step the 7 ms of milestone 1's two budgets, which were set for eight
    performance cores. A miss of the mark with the tick under 16 ms is no miss of the criterion.
    A server's capacity at the game's weight is milestone 5's. Rules out a ballast world built
    for the criterion.
  - *Converged is the join's full frame staged, with the client's rows equal to the server's
    rows of the frame's tick: through the wire's quantiser where the wire quantises, exact for
    claimed entities and every other field.* The wire quantises the pose of an unclaimed entity,
    so an exact comparison cannot pass. The quantiser's own tests and the server's hash see what
    the comparison may hide. A client with worlds is converged when it has also applied the
    frame, with the regions it names loaded.
  - *A full frame is sent under a join budget, and the server's reliable channel compresses a
    message before it fragments it.* A join's frame carries each relevant region's document
    whole beside its spawns, and for 256 walkers each is about 115 kB: seven seconds of the
    default budget as the wire stands. No digest is sent at milestone 4, since `Client` keeps no
    overlay to check one against and a region whose entities move has another at every tick; the
    cache and `OverlayRequest` are a row. `net-facade` reads the frame's bytes compressed, with
    and without a repeat for a record equal to the one before it, and builds the repeat only if
    it saves a tenth. A server expands nothing a client sent. The join budget is sixty packets a
    second for at most four clients at once, which counts on a frame under 50 kB; a larger one
    raises the budget in proportion. An unclaimed entity's `Velocity` travels whole; its
    quantiser is a row.
  - *A hosted linux-x64 runner's journal is the x86 recording.* The criterion asks that x86-64
    code computed the hashes, at the pinned baseline. It is replayed on a hosted linux-arm64
    runner and on the M1. Rules out waiting for an x86 machine to record on.
  - *A correction is a reconciliation that re-simulates, counted from the tick the join's full
    frame is applied, and the one that follows a join or a resync is accepted and counted.* A
    resync after the join counts as one correction whether or not a tick is re-simulated, since
    a character that stood through it re-simulates nothing and is set back all the same. The
    criterion is held for a kinematic character in the walk's form (D190) and for a dynamic
    capsule: D1 calls it the test that determinism is doing its job, and a character placed by a
    ray asks nothing of the solver. It is read in two processes on the M1 and in a replay whose
    count is a function of its seeds. The owner's answer of 24 December 2026.
  - *Milestone 4 exits on the M1's files and on CI.* The server tick and a join on x86-64 are
    not read and are carried to milestone 5; neither is called met. No step waits on a hosted
    macOS runner.
  - *A pull request compares linux-x64, windows-x64 and linux-arm64, and the M1's merge run is
    compared with each push's linux-x64 file,* whose run the next push does not cancel. The
    Haswell-masked run is nightly.
  - *The transport is the engine's own, over UDP and unencrypted, and an encrypted session is
    never the engine's own protocol.* Weighed by one measure against a library of the netcode
    kind and against QUIC through `quinn-proto`. In 2026 the netcode line published five
    advisories: three of high severity, each a nonce reused, fixed by the reference's author;
    two on the fork, one a remote panic. `renetcode` has released nothing since January and
    left a report of four of them unanswered, and its fork, one maintainer's, fixed those four.
    QUIC published eleven, ten of high severity, mostly a remote panic or memory exhaustion;
    each of the four read in full on `quinn-proto` was fixed in a release of its day, by the
    project's maintainers. The engine's own transport is exposed to a remote panic and to
    memory exhaustion as they are, with fewer readers, and to no nonce reuse only because it
    encrypts nothing. So the records do not carry the choice. What carries it: nothing is
    exposed at milestone 4, whose sessions are over loopback; an encrypted backend behind
    `Transport` is an addition of 12 to 15 runs, chosen on that day's record; a library now
    costs 5 or 10 runs, twelve or forty crates, and for QUIC a C toolchain on every target of
    the cross lint. Were a library taken now it would be QUIC. Rules out a C library behind
    our own FFI. The owner's answer of 24 December 2026.
  - *A server is for players its host trusts, and says what it does not defend.* It keeps no
    state before a keyed cookie returns and until then sends nothing larger than it was sent,
    holds a connection to a random token, caps its connections, and requires its parsers not
    to panic on any input, which is a requirement and no proof. A join names a player key sent
    in clear, which a reader on the path can take. Rules out a password and accounts at
    milestone 4.
  - *A player is a seat, and milestone 4 keeps nothing of one.* D118 has a session applier spawn
    a player's entity or re-claim one the game keeps across saves. Milestone 4's game keeps
    none. A leave or a timeout despawns the player's character. A key names a seat only while
    the server holds it. A connection that presents the key of a held seat takes it with no
    session event in the tick: the old connection ends in that moment without a `Leave`, its
    client is told and does not reconnect by itself, the new one is answered as a join is, and
    the player's readiness is withdrawn through the frame. Of two live clients with one key the
    later holds the seat. The server binary writes a journal and no save, and a world started
    from a save despawns a character no player claims. So a player who comes back starts as a
    new character. The owner's ruling of 24 December 2026: asked what becomes of the character
    of a player who leaves or loses the connection for too long, the owner chose a fresh start,
    and was told that a quick reconnect keeps the character. Rules out a map from a key to a
    region in the save container, and an identity in `Join`, at milestone 4. The returning
    player is a row.
  - *`net`'s parsers have a second reader at their first review and a seeded mutation harness
    in CI.* A panic aborts the server.
  - *Readiness is a field of `TickInput`, keyed by player and region and applied after the
    sessions.* `TickInput::sessions` holds one event a player a tick, a client readies several
    regions in one, and a `Ready` there could displace a `Leave`. The server withdraws an entry
    when the region leaves that client's relevance, at a resync, and when a new connection takes
    the seat. Rules out `SessionEvent::Ready`.
  - *The journal is numbered segment files, each written once by `Io::replace`, and its header
    records what its world was built with.* The region policy, the pinned set, the layout's
    content hash, gravity and the region collision budget decide hashed state and are in no
    frame. A replay builds from the header alone and fetches tables and baselines from a store,
    so a recording's packs travel with it. A journal ends before its first missing number or its
    first segment of another session, each segment carries its session's identity, and a process
    that aborts loses the ticks not yet in a whole segment. Rules out an appending writer in
    `lactose-io` at milestone 4.
  - *A `Leave` that cancels a held join also reaches the applier, and a checkpoint records every
    `ClaimedBy`, `StreamingAnchor` and `StreamingTarget` row.* A player with a row and a held
    join otherwise keeps the row, and a checkpoint of one row a player loses a target.
  - *A region opens to a client's packer at that client's `ClientReady`, a full frame's regions
    open with the frame, and a client holds a full frame until its regions have answered.* A
    client whose store answers `Pending` has not loaded a region whose relevance the channel
    delivered, and refuses its spawns. The server keeps no frame back for a client's load: a
    receiver stages nothing before its full frame, so a frame that waited for acknowledgements
    would wait for good. `Client` keeps a full frame, and the frames staged behind it, out of
    its worlds until each region the frame names has answered `Ready` or `Failed`, for five
    seconds at the most; the prediction world then pops the full frame in a step of its own,
    and the frames behind it enter that world's inbox once it has (D201). A region fails by
    its lookup, by that limit, by a bundle that cannot be
    built or by a world's sync point, and one rule holds for all four: one resync for the
    region, counted by region across the resync, and out at the second, which is `Stop` for the
    region of the player's own character. A region the limit left out asks once more when its
    lookup answers. A load refused for an entity the client still holds elsewhere is no fault of
    the region's file; it is counted, and is a region's first failure but in one corner, a
    region with one failure that a full frame did not name (D201).
    A resync takes the same path, with `ready` cleared and the player's readiness withdrawn
    through the frame. For each region sent and not yet open the packer keeps the entities its
    document placed that have left it since. It names none of them to that client while the set
    stands. The set ends at the opening or at the delivery of the region's leave, and each
    entity that no other set holds is then sent whole beside its move, or a tombstone that names
    its key. A full frame ends every set with nothing owed. An acknowledgement of an earlier
    stamp opens nothing. A tombstone names the key as well for an entity whose whole send is not
    yet acknowledged. The receiver's rule, `JoinAccepted`, `ResyncRequest` and
    `StagedFrame::full` stand. A whole client's load follows its frame, inside its 2 s. Rules
    out a full frame kept on the server for a client's acknowledgements, and region changes
    staged ahead of a full frame. Open: an entity the client still holds elsewhere when a
    document that places it loads, whether an earlier document placed it or a handle names it,
    which costs that client a resync.
  - *The session's region policy is activation 1, streaming 2, release 2.* A larger release
    radius releases nothing on a grid of four by four. With no gap, a character's row moves to
    the neighbour region only a margin past the border, and a character whose neighbour is not
    loaded is held at the border, row and position both, by a test of the region under its
    position: one already past is not moved back, goes no further and changes no row.
  - *A region load that ended is not tried again at milestone 4.* The driver's rule stands
    (D175). A join held in such a region is ended by a `Leave` in the next frame and its client
    told. The retry is a row.
  - *The re-simulation budget is half of what a whole client's frame leaves of 16.67 ms at its
    99th percentile, 5 ms at most, and the ring's depth is that over the running median of a
    re-simulated tick, sixty at most.* A depth under twenty goes to a planner's decision.
  - *A tick lets go of at most one region if the step that lets six go costs a server over
    4 ms* on the quiet M1; otherwise no bound is built.
  - *The renderer reports a light bin's overflow.* D194 asked it of this plan, and milestone
    3's record read bins past their 31 at every station under 256 lights. One small lane,
    `bin-report`, with `reviewer-gpu`, which the owner approved on 24 December 2026. No
    criterion reads it, and milestone 4's own frames hold sixteen lights.
  - *No lane is built for a `VkDevice` lost under MoltenVK, and `bin-report` changes the
    tool's gate.* By the owner's ruling of 24 December 2026 MoltenVK left the M1's gate and
    KosmicKrisp stays (D154's addendum of that day). So the lane D195 owed if MoltenVK stayed
    is not built, and the gate of the row "Device-lost recovery" goes to 5 by its own words.
    `bin-report` makes `cargo xtask gpu` with no `--driver` the Metal step and the Vulkan step
    under KosmicKrisp, and keeps `--driver moltenvk` and the drivers a measurement runs under.
    Of milestone 4's lanes it alone changes a pass, so its merge alone runs the Vulkan step
    under MoltenVK by hand.
  - *The claim policy is no system of `net`'s. It is decided at milestone 4 and built at
    milestone 5.* A policy is a `#[system]`, which section 8.1 gives to a boundary crate or a
    lint-file carrier whatever it writes (D152), and `lactose-net` is neither. `ClaimedBy` is
    `derived` and unhashed, but a claim decides predicted spawn keys, so one written between
    ticks and not journaled would part a replay. The session holds nothing a player can claim.
    A spike and a planner's decision set the policy's rules, the sleep-state rule and the
    solver's baseline.
  - *Re-gated to milestone 5:* the overload ladder's climb and `decimate`; player profile
    portability; the gather split from extract; lag compensation's history; region resources
    corrected in the prediction world; the build of the claim policy, the sleep-state rule and
    the solver's baseline.
  - *The plan is built whole.* `predict-claims`, `server-regions` and `save-paths` are on no
    criterion's chain, 26 runs of the floor, and stay: the owner's answer of 24 December 2026,
    given the floor of 171 runs and about 390 expected. `bin-report` came after that answer and
    made the floor 177, about 410 expected, which the owner was told. A project review's
    findings then added a third round to `net-scene`: the floor was 179, and the expected count
    still about 410, which the owner was told in text. A third round in `net-facade`, for what
    the packer keeps of a region before it opens, then made the floor 181 and the expected count
    about 415, which the owner was told in text.
  - *What the owner was told and did not rule on.* Before the questions the owner was told in
    text that the server's speed is read on the M1 alone, with its x86-64 half not measured yet
    and carried to milestone 5, and that player profile portability, the overload ladder and the
    build of the claim policy go to milestone 5. The owner raised no objection. After the
    answers the owner was told that a resync after the join counts as one correction of
    criterion 3, which is stricter than the reading answered on. They are this plan's choices
    and no ruling of the owner's.
- Rules out: a facade for a crate no lane of milestone 4 writes against; a criterion called met
  on a hosted runner's timing.
- What would change it: a second machine at hand; a network's part of the tick over 6 ms; a
  tick's P99 over 12 ms, which brings the ladder back; a build that is to leave the owner's
  machines, which brings the encrypted transport due; the owner knowing that strangers will join
  a server, which makes QUIC now no dearer than a backend later; a runnable time that does not
  move with a scripted pause, which drops the held tick's exception; a full frame over 100 kB
  compressed, which takes a region's document apart from the save's records; the dynamic capsule
  missing criterion 3's bound, which brings the solver's baseline into milestone 4; the owner
  wanting a character found where its player left it, which brings a server that saves into
  milestone 4, at least eleven runs and about 25 expected, with where a return joins still to be
  designed.
- Driven by: architecture section 22; D1, D118, D121, D124, D129, D130, D131, D139, D143, D151,
  D152, D153, D154, D156, D167, D174, D175, D190, D194, D195, D197; milestone 3's record at
  `40a579d7`; the two reviews of the plan's drafts; the project review of 24 December 2026,
  twenty-one findings on what milestone 4 builds on, the review of the plan's pass on them and
  the review of its answer; the rows of `docs/plans/milestone-4.md`, section 2; the owner's four
  answers and three rulings of 24 December 2026.
- Replaced: D124's "`net`'s policy at milestone 4", by a policy that a boundary crate or the
  game declares and milestone 5 builds. D118's journal that "records the joined players" at its
  checkpoint, by one that records every row a session wrote, with the held joins and the
  requested regions as before. D121's packer that names an entity of a region "only once the
  reliable channel has delivered that region's `RegionRelevance`", by one that names it from the
  client's `ClientReady`, a full frame's regions apart. D131's content resync "once per failing
  frame tick", by one for a region, not asked again until the region has loaded or left the
  client's relevance. D175's "`Pending` leaves the region out of the fold", by a change kept
  until its lookup answers and a full frame held until its regions have. D129's relevance
  message "which `net` sends uncompressed", by a server's reliable channel that compresses each
  message it sends; the overlay's bytes are `Overlay::encode`'s as before, and the cost D129
  accepted is read again by the row on whole components. Nothing of the architecture beyond
  D198's amendments.
```

### Verification rows

New rows are appended after row 323, the table's last at `2337c537` and at `2865c66c`. Every
other row of section 2 changes when its lane merges. The eight gate cells replaced below are of
rows that milestone 3's record left as they were.

~~~
--- new row ---
| Milestone 4's server tick on x86-64 (D199): section 22 holds the tick of a server with thirty-two clients to 16 ms. It is read on the Apple M1 alone, in result file `net-32`. The server ships for Linux on x86-64 and no such machine is at hand. Not read, and carried: the tick and a join's time on an x86-64 machine, and a client and a server on two machines. A hosted runner's figure is recorded as a runner's and proves no timing | 5 |

--- new row ---
| A simulated client is `net`'s client end with no world (D199): it sends every kind of message a client sends, by a script, and one whole client beside thirty-one of them is recorded in result file `net-32`. Open: a server's tick beside thirty-two whole clients, which no machine at hand can run; the resync requests and the timing of acknowledgements that a client's own state produces and a script does not | 5 (before a game is played by more than its testers) |

--- new row ---
| A server's capacity at the game's weight (D199): milestone 4 holds the tick less its step to 9 ms on `walkers`, whose step is light, as the plan's own mark. Milestone 1's two budgets, which the mark leaves room for, were set for eight performance cores. Open: the tick of a server that steps the game's world with thirty-two clients, the gather's share of it as changed rows grow (the row "`lactose-net-api` is implemented"), and whether `columns_erased` needs an iterator that allocates nothing | 5 |

--- new row ---
| What a server that strangers may join owes (D199): milestone 4's server keeps no state before a keyed cookie returns and until then sends nothing larger than it was sent, holds every connection to a random token, caps its connections, and requires its parsers not to panic and to keep to named caps, which a harness and a second reader hold and nothing proves. Not defended: its traffic, the token and the player key travel in clear, so anyone who can read the path can read a session and speak as a player, and a player is whoever holds their key. Open: the encrypted transport, a second backend behind `Transport` from a library reviewed outside the project and chosen on that date's record of it, read by one measure (advisories, their kind, how fast each was fixed and by whom); the parsers' own record by then, since a remote panic and memory exhaustion are theirs to have as they were both libraries' in 2026; a password, accounts, bans, a client that cheats within its inputs. No document states a guard as met until it is | 5 (before a build leaves the owner's machines) |

--- new row ---
| The claim policy (D124; D199): D124 gave `net` a policy at milestone 4. A policy is a `#[system]`, which section 8.1 gives to a `[boundary]` crate or a crate of `[lint_file_carriers]` whatever it writes (D152), and `lactose-net` is neither, so the policy is a system of a boundary crate or of the game. `ClaimedBy` is `derived`, not saved, hashed or replicated, but a claim decides predicted spawn keys, so one written between ticks and not journaled would part a replay. Milestone 4's session holds nothing a player can claim, and the claim systems that exist are scripted in the spike's test. Decided at milestone 4, by the planner's decision after `predict-claims`' spike: the policy's rules, two players at one body among them, and the crate that declares it. Open: the build, with the sleep-state rule (the row "A claimed body's sleep state") and the solver's baseline (the row "Solver history departure in the prediction world") | 5 (with the first interaction two players share) |

--- new row ---
| A host's upstream at thirty-two players (D199): `SendBudget`'s default is 33 kB a second for a client, about 8.4 Mbit/s for thirty-two before headers, and milestone 4's session fills it. A join budget adds 33 kB a second for each of at most four clients that are joining, and more if the session's full frame is over 50 kB in the form `net-facade` fixes. Open: the budget a home line bears, and what a lower one costs a join's time and the interval at which a crowd is updated | 5 |

--- new row ---
| An unclaimed entity's `Velocity` travels whole (D199): the wire quantises an unclaimed entity's translation and rotation and nothing else, and `Velocity`, 48 bytes, is replicated and gained by every body at its first write-back. In milestone 4's session it is about half of what changes in a walker each tick. In a full frame the reliable channel compresses it beside the region's document, which holds the same bytes, so what a quantiser saves there is read and not assumed. Open: a quantiser for it in `lactose-net-host`, an addition after that crate's freeze, decided from `net-pack`'s figures with the row "Whole-component records against a field-level diff (D129)" | 5 |

--- new row ---
| The overload ladder's climb (D199): section 9.7's ladder is not built at milestone 4, whose criterion is read with it idle. The activation radius and the join cap are deployment parameters of the server binary. Open: the climb by a tick over budget, which must enter the tick as a journaled input, and `decimate` | 5 |

--- new row ---
| Lag compensation's history and the input sample's schema version 2 (section 9.5; D199): `LagCompensationHistory` is a named place with no shape | 5 (with the first system that asks for a past pose) |

--- new row ---
| A returning player (D118; D199): D118 has a session applier re-claim the entity the game keeps for a player across saves, found by a persistent component of the game's. `SessionApplier::apply` is given a `PlayerId`, an identity for one session, and a `Join` carries a region alone, so nothing a save could hold reaches the applier. Milestone 4 keeps nothing of a player, by the owner's ruling of 24 December 2026: a leave or a timeout despawns the character, a player key names a seat only while the server holds it, and the server binary writes no save. Open: the saved identity a journaled `Join` carries, a digest of the key and never the key, since a journal and a save are files a host shares; the row the game keeps, and what a leave does with it; the region a return joins in, which the server must know before that row's region is loaded; a row saved while claimed, re-claimed and never doubled; a server binary that saves and starts from its save | 5 (with the first state a player keeps) |

--- new row ---
| A region load that ended is not asked for again while an anchor keeps its region in the ring (D175; D199): the driver ends a region's load on any failure but a refusal by the store's own budget, which it tries again (`crates/app/README.md`, "Streaming"), and the lifecycle asks again only when the region leaves the ring and enters it again. Milestone 4's server ends a join held in such a region and tells its client, and a character beside the region is held at its border. Under thirty-two routes that cover the grid no region leaves the ring, so the region is missing for the session. Open: a retry by the driver for the kinds of failure a second try can change, its interval, and what a player beside the region is told | 5 (before a server runs for longer than a session) |

--- new row ---
| A region's document travels whole (architecture section 9.3; D199): section 9.3 lets a server send a digest that a client verifies against its cached copy. `Client` hands `RegionRelevance::to_bundle` no cached overlay, so a `Digest` is refused, and milestone 4's server sends none: a client that joins holds no copy, and a region whose entities move has another overlay at every tick. `RegionRelevance::with_digest`, `OverlayRequest` and the client's cache are built by no lane. A join's full frame carries each relevant region's document beside its spawns, and the server's reliable channel compresses the message. Open: the cache and its policy, which `crates/net-api/README.md` gives to `net`; whether a full frame's document need carry what its spawns carry beside it, which is most of a region of entities spawned at run time; decided from `net-facade`'s reading of the session's full frame, recorded in the row "Whole-component records against a field-level diff (D129)" | 5 |

--- the row "Player portability between hosts": replace its gate cell ---
5. Re-gated from 4 (D199): milestone 4's server keeps nothing of a player past its leave, and carrying a player's rows between hosts needs a proof of who the player is, which it does not build

--- the row "Two section 5.2 and 9.7 features are not in the ECS facade": replace its gate cell ---
5 (decimation, with the overload ladder's climb, re-gated from 4 by D199; `ordered` and per-region reductions, first needed by game systems)

--- the row "Region resources mutated after relevance": replace its gate cell ---
5. Re-gated from 4 (D199), on the row's own condition: before a game predicts an owner's despawn or region move

--- the row "A frame that waits, for a region": replace its gate cell ---
5. Re-gated from 4 (D199): milestone 4 builds no shown server with clients, and the server binary shows nothing

--- the row "The reconciliation tolerance (D124)": replace its gate cell ---
4 (the defaults, re-set from `net-replay`'s absorbed figures); 5 (the doubling, with the sleep-state rule's build, re-gated by D199)

--- the row "Solver history departure in the prediction world": replace its gate cell ---
4 (the trigger, named by `predict-claims`' spike, and the lever, by the planner's decision after it); 5 (the build, re-gated by D199)

--- the row "A claimed body's sleep state": replace its gate cell ---
4 (the rule, by the planner's decision after `predict-claims`' spike, with the claim policy's rules); 5 (the build, re-gated by D199)

--- the row "Device-lost recovery (architecture section 19)": replace its gate cell ---
5 (the figure on other Apple GPUs; and a `VkDevice` lost, the wait after it and the drop, on the first driver a test can lose one on, a PC's: MoltenVK left the M1's gate by the owner's ruling of 24 December 2026, so no lane of milestone 4 builds them, D154's addendum of that day, D195, D199)
~~~

### Other text

`crates/app/README.md`, `crates/net-host/README.md`, `crates/net-api/README.md`,
`crates/predict/README.md` and `crates/sim/README.md` each list under "Not in this crate yet"
what this plan gives a lane. Each sentence changes in that lane's merge and not here. So do the
texts the project review and the two reviews after it showed wrong or short (decisions 5.2 and
5.15). In `net-facade`'s merge: `crates/net-host/README.md`'s rule on what opens a region to the
packer, its full frame's regions that count as delivered, its bullet on `ready`, its sentence on
what the channel's report of a delivery is for, "Moves", the tombstone and the bullet on what
does not converge; `ClientReady`'s doc in `crates/net-host/src/message.rs`; the model's
`delivered`, `relevance`, load and `CookedChurn::reaches`; and `crates/net-api/README.md`'s
sentence on a lost spawn. In `net-wire`'s merge: `crates/persist/README.md`'s two sentences that
the relevance message is not compressed. In `server-net`'s merge: `Server::relevance`'s doc on
one message shared between clients. In `client-worlds`' merge, on `session-design`'s contract:
`crates/app/README.md`'s `Client::push`, steps 2, 5 and 8 of "The client's frame", and
"Streaming", *The remote client*. In `journal`'s: `crates/sim/README.md`'s `Leave` that is all
of the leave for a held join. In `save-paths`': `crates/app/README.md`, "Saves and loads", and
`ErrorPolicy`'s doc. In `net-scene`'s: `RegionPolicy`'s doc and `crates/sim/README.md`'s
neighbour that is loaded. `crates/presentation/README.md` and `crates/anim/README.md` name the
interpolation of a remote phase as `lactose-net-host`'s for milestone 4: `net-facade` shapes it
and `client-bin` shows it. `crates/renderer/README.md` lists a count of the bins that overflowed
as not built, and its sentence changes in `bin-report`'s merge. So do `tools/xtask/README.md`'s
texts on the M1's gate: the command table's row, "GPU runs", and the note on what is run by hand
on the M1.

## 7. The exit

Milestone 4 exits when these have happened, in this order.

1. A measurement commit exists, named as D165 names one, and holds every lane of track N,
   `pair-order`, `server-regions`, `net-scene`, `bin-report` and `swarm`. The M1's quiet window has
   run on it, and `net-32`, `net-solo`, `net-replay` and `server-regions` are on main for the M1,
   each from a run that section 4 does not void, or with the verdict section 4 gives where no run is
   a reading. Every void run's figures are in its file.
2. Every queue of section 3 has drained, so section 22's delivers are on main, and the spike's
   own packer, input task, estimator and link are gone from the tree.
3. A push at or after the measurement commit has a green `sour (architecture)` over linux-x64,
   windows-x64 and linux-arm64, and the M1's comparison with that push's linux-x64 file is
   equal. A nightly at or after it has recorded the session on linux-x64 and replayed it on
   linux-arm64, and its Haswell-masked run is equal or its finding is in the row. A macOS leg
   that was given no machine holds nothing here; the row says which legs ran. The run ids are
   in the rows.
4. The M1 has replayed that nightly's journal with every hash equal.
5. The UDP transport has passed `lactose-net-host`'s suite on three platforms, and the lane's
   entry records the freeze.
6. The coordinator's pass has left every row of `docs/verification.md` whose gate names
   milestone 4 Done or re-gated.
7. A `reviewer` and a `reviewer-concurrency` read each criterion of section 1 against its test and
   its file. They report one verdict for each: met; met as restated, naming the decision; not read
   and carried to milestone 5; or not met. The x86 halves of criteria 1(b) and 1(c) get the third
   and no other. Criterion 3's verdict is of the route at its pace, and the best one open to it is
   "met as restated (D203)", if the owner so rules at step 8, never "met": the reading is looser
   than the criterion's words, which name static geometry and no pace. The capsule's walk at 1 m/s,
   from `net-replay`, and the join pressed along a static, from lane `pair-order`'s eight runs
   beside the trial's, are reported beside it with their counts, their bursts and their jumps or
   sizes, as static geometry the reading does not hold (decision 5.4). A hold of the plan's own that
   was missed, decision 5.2's 9 ms among them, is reported beside the verdict and does not change
   it. They check that no run was a reading section 4 rules out, that each void run was voided for
   the verdict its rule names, and that a held tick set aside met decision 5.2's terms, and they
   re-run what they can on the M1. A measurement that ended with no reading and a miss among its
   runs gets "not met", with the void case named, and never "not read".
8. The owner rules on every "not met": another lane, or a restatement recorded in the decisions log.
   The owner rules in the same way on the two cases reported beside criterion 3, whatever the
   route's verdict is: criterion 3 is "met as restated" only by that ruling, and the sentence that
   restates section 22 is applied then and not before (decision 5.4). If the owner has answered
   section 9's second question with "milestone 4 must hold them", there is nothing to rule here: the
   two cases are tests by then, and they pass or criterion 3 is not met. A lane ruled here that
   changes a measured input, as any mend of the solver does (decision 5.16), is one the measurement
   commit must hold (section 4). The commit is then named again after that lane's merge, and every
   measurement that reads the input runs again on it: by D165 a figure a measurement gave before the
   commit proves no criterion. So a "not met" for criterion 3 that the owner answers with a lane
   costs the fix, which is not found, and a second quiet window. The owner is told of every hold of
   the plan's own that was missed, of every miss in a void run whatever later runs showed, and of
   every held tick that was set aside, with its figures. A criterion not read is no miss and is not
   ruled on here.
9. The owner is asked whether a project review reads the seams at that commit.
10. The planner writes the milestone 5 plan.

## 8. What this plan could not verify

- This plan ran nothing and built nothing. Every figure in it is a row's, a result file's, a
  decision entry's, a size the code asserts, or a public page's.
- The check against main at `2337c537` ran nothing either. It read the fourteen rows the record
  changed in `docs/verification.md` and the row it appended, the two addenda of the decisions
  log, `docs/results/README.md`, and `region-cycle`'s file for the unload. The record's other
  files were read only through the figures those rows quote.
- What milestone 3's exit still decides. Its reviewers' verdicts and the owner's rulings on
  them are not in the tree. Decision 5.12 and section 6 say what each would change here, and
  nothing else of this plan was shown to depend on them.
- The record of the ruling on the M1's gate was read on main at `9f771d19` and not merged:
  D154's addendum of 24 December 2026. It names the hand run that section 3's rule names, and
  gives the tool's change to `bin-report`. Row 202's gate cell is there as it was, so section 6
  replaces it.
- The coordinator's change to section 22's sentence on overlay records is on main since
  `9f771d19` and not in this branch's tree. Section 6's counts were run over both files, main's
  at `2865c66c`: each OLD once in each, and no NEW in either.
- That `bin-report` is six runs. `crates/renderer/README.md` prices the report at a counter and
  a word. Nobody has written the atomic add in the binning's stage, and what it asks of each
  backend's barriers is `reviewer-gpu`'s to find. The tool's change was read in
  `tools/xtask/src` and its README and was not built: the constant, its reader in `main.rs`,
  its two in `measure.rs`, and the tests that assert it. That a measurement keeps both
  drivers is this plan's reading of a ruling that names the gate alone.
- That `bin-report` is the only lane the run under MoltenVK touches. It is so by the lanes'
  scopes in section 3. A lane's diff decides, and `client-bin`'s is the one to watch.
- That a frame of milestone 4 hands the renderer sixteen lights. The count is `LIGHTS` in
  `game/game-sim/src/walk.rs`. What a client with two worlds extracts was not read from a
  frame.
- That no hold is met after the join in `net-solo`. It follows from the record's 24.2 ms and a
  region's side of travel at the route's pace. Nothing has measured a client's `Background`
  workers while it predicts, or a server's under thirty-two anchors.
- No finding of either review was shown wrong from the code or from a page. Each was read
  against the file or the page it names and stands. No finding of the project review was shown
  wrong either. The second review's count of QUIC's advisories was read again on the project's
  page: eleven in 2026, five of them in full.
- The project review's probes were not run again, and its pass through this plan built nothing.
  Findings 1 to 6, 8 to 10 and 12 to 19 were read against the lines they name, in this tree.
  Findings 20 and 21 were read through the lines the review quotes from
  `crates/net-api/src/staged.rs` and `crates/predict/src`. Finding 11 is the coordinator's and
  was not read. Lane `client-fold`'s merge was read on main at `2865c66c`, in the documents it
  changed and in the fold of `crates/app/src/client.rs`, and not in its tests.
- That a client can hold a full frame as decision 5.2 has it. The review of the project review's
  pass ran no probe, and neither did the answer to it. The sequence was read against
  `crates/net-host/README.md`, `crates/net-api/README.md` and `crates/net-api/src/staged.rs`,
  the models in `crates/net-host/tests/common/mod.rs`, `crates/predict/README.md`'s
  "Reconciliation", and `Client::push` and the fold in `crates/app/src/client.rs` on main at
  `2865c66c`. Not shown: that the prediction world takes a full frame popped late by a load as
  it takes one late by its flight; what the frames kept behind a held frame cost the step that
  pops them; that a store's lookup always answers, which the limit stands in for; that a client
  keeps a loaded region's content resident across a resync, which is row 292's to decide; how a
  client knows that a region that failed holds its own character, which is `session-design`'s to
  state.
- A join's time. A bot's 0.9 s and 1.6 s are arithmetic on the link and the two budgets. A whole
  client's load of a join's regions follows its frame and has no figure: the record's 24.2 ms is
  one region's collision. `client-worlds` records the hold and `net-solo`'s ten joins read it,
  both after `lactose-net-host` freezes, so the notice that would shorten it is an addition
  after the freeze.
- What a resync costs a player with `ready` cleared: the character stands for about the frame's
  flight and a round trip. `client-worlds` records the stand and the distance, and criterion 3
  counts each resync as one correction. Nothing shows how many a ten-minute run meets.
- That a client told its seat was taken hears it. The reason travels unacknowledged, and
  decision 5.8 says what follows when none arrives.
- That `net-scene`'s mover can ask whether a region is loaded. `World::region_mode` answers a
  system that takes the world whole, and no per-entity parameter does
  (`crates/ecs/src/param.rs`). Whether the border rule costs the mover its parallel form is the
  lane's to find.
- That `net-scene` is nine runs, and that `server-net` holds at eight with the seat and the end
  of a held join in it.
- The size of `walkers`' cooked packs as a nightly artifact beside the journal, and what a
  segment a second, each an atomic replace with its syncs on the IO pool, costs beside a
  measured tick. `net-32` runs with the journal on and would show the second.
- Where macOS runs a swarm at utility class beside the server, and what that costs the tick. No
  figure exists for a bot, for the packer or for the session's step. The review's probe is a C
  model on a loaded machine. `net-32` prints the two figures that void a run; whether a run
  passes them is not known.
- That a process's runnable time reads what decision 5.2 asks of it on the M1. The SDK's
  header declares `ri_runnable_time` beside the two fields the swarm's figure uses. No run has
  shown that it rises with a pause and stays low without one, or what the server's background
  threads add to it in an ordinary tick. `swarm` owes that proof, and without it the held
  tick's exception is dropped. The figure is the process's and sums over threads; macOS gives
  no such figure for one thread that this plan found.
- A full frame's encoded size. Decision 5.2's 115 kB of spawns is a sum of the components'
  asserted sizes with keys and headers guessed. Its 115 kB of documents is the same sum over the
  components the code declares persistent. No run has encoded either, and row 120's figure for a
  moved-in row, 45 bytes of framing on four components, would add about a fifth to the documents
  if a spawned row is framed alike. The 45 to 49 kB is the second review's model of the repeat,
  not this plan's. The repeat's saving rests on four components being equal from walker to
  walker and a fifth for three neighbours in four as `walk.rs` spawns them, which was read and
  not shown for later ticks. That zstd brings documents and spawns together under 50 kB rests on
  a review's synthetic frame, built at the plan's component sizes with its framing guessed:
  about 240 kB as it stands and about 24 kB compressed. It is an estimate over a synthetic
  frame, and no figure of the shipped encoder. `net-facade`'s probe replaces all of it before
  the frame's form is fixed, and `net-pack`'s first figure shows whether four clients at once is
  the right count for the join budget.
- That zstd at one version and level writes the same bytes on aarch64 and on x86-64. `session`'s
  recorded hashes rest on it once the channel compresses, and it was read on no page and run on
  no machine. `net-wire`'s golden message is the check, and decision 5.2 says where a difference
  goes.
- What leaves a region before it opens. The rules of decision 5.2 were read against
  `crates/net-host/README.md`'s "Moves" and its bullet on what does not converge, the model
  packer's `pending`, `delivered`, `set_relevant` and `resync`, `StagedFrame::despawns`,
  `crates/ecs/src/bulk.rs` and `crates/sim/src/systems.rs`, and this plan ran nothing. The
  review of `a10fff23` ran a model of its own of the merged packer, receiver, fold and hook with
  those rules: one client, four regions, five entities, 12,000 seeds a line. As the rules then
  stood it ended with a ghost in 44 runs, and under the texts now in rules 3 and 4 in none. That
  model is no shipped code. It has one packet a tick, no send budget, no claims and one world,
  and it is far denser than `session`, so only its orders carry over. Not shown: the same on the
  models of `crates/net-host/tests` and on the real packer, which `net-facade` and `net-pack`
  owe; how often a load is refused for an entity the client still holds elsewhere, by either
  order, in `session` or from `net-32`'s whole client; what the wire's tombstone by key costs
  the receiver, which is `net-facade`'s to state.
- That one resync for a region ends every loop. The four ways a region fails were read in
  `crates/app/src/client.rs` on main at `2865c66c`, in `crates/app/README.md`'s steps 2, 5 and
  8, and in `crates/sim/src/region.rs`. Not shown: that a region refused by one world and loaded
  by the other can be left so, and how a client tells that a document of the same stamp placed
  the entity a load was refused for, which are `session-design`'s to state.
- That no digest is sent. `Client`'s `to_bundle` call was read in this tree and on main at
  `2865c66c`, and no row of `docs/verification.md` names the cache, `with_digest` or
  `OverlayRequest`. What a cache would save a session whose regions seldom change was not
  estimated.
- That the linux-arm64 job builds: the pinned toolchain, nextest and the vendored Rapier on
  that runner. The host's page,
  `https://docs.github.com/en/actions/reference/runners/github-hosted-runners`, lists the runner
  as standard for public repositories. The job's first run is the proof.
- The libraries of decision 5.7. Each was read from its public pages on 24 December 2026 and
  none was built: `https://crates.io/crates/renetcode`,
  `https://github.com/lucaspoffo/renet/issues/207`,
  `https://github.com/mas-bandwidth/netcode/security/advisories`,
  `https://crates.io/crates/renetcode2`, the changelog and
  `https://github.com/UkoeHB/renet2/security/advisories`,
  `https://crates.io/crates/quinn-proto`, `https://github.com/quinn-rs/quinn/security/advisories`
  and `https://crates.io/crates/ring`. Not established: whether `renetcode2` 1.0.2 carries the
  fix of GHSA-8mrq-q9c6-h23v, or whether that flaw reaches `renetcode`; whether a datagram can
  reach the `unreachable!` in `renetcode`'s packet path; which of QUIC's eleven reach a server
  that sends datagrams and limits its streams; that each of the six not read in full was fixed
  on its day, which their dates suggest and their pages would show; the licences of QUIC's
  tree beyond `ring`. The crate counts are estimates and no lock's, and the runs for the two
  libraries and for a later encrypted backend are this planner's estimates.
- That `hmac` 0.12.1 resolves as its manifest says. Its page asks for `digest` ^0.10.3 with
  the `mac` feature, the lock holds `digest` 0.10.7 and `sha2` 0.10.9, and no lock was written.
- That hosted runners deliver UDP over loopback, and how long the Windows leg of the pull
  request's `sour` job takes.
- Which emulator runs the Haswell-masked baseline correctly and in what time, and under what
  licence it may be fetched in CI (row 147).
- That the boundary build ID can be equal on three platforms, given the checkouts' line endings.
  Criterion 2 needs it, and `session-design` decides how `app` computes it.
- What the session's step costs, and so whether 9 ms for the network's part is generous or
  tight. Row 99's gather figure, 0.46 ms, is for another scene.
- Criterion 3 under the clock script. The baseline stands at 0.9 and 1.0 corrections a minute,
  at the bound. Nine of each are in the stall's cycle and decision 5.4 counts the stall apart;
  no run shows the count that leaves. None shows either character on cooked collision, nor a
  dynamic capsule over terrain whose regions enter and leave the solver. `predict-claims`'
  spike has since read the capsule on `walkers`' terrain, its meshes built from the heights
  and not cooked, with regions that enter and leave (decision 5.16).
- That the lap of decision 5.4 holds collision all the way round. The grid's cells and the
  walk's cell were read, and the terrain of the twelve outer cells was not walked.
- The client's frame time, which decision 5.13 reads in `net-solo`. No file of milestone 3's
  record holds it: the four read the GPU's time for a frame, the picture, a region's cycle and
  memory.
- That `walkers` holds thirty-two input-driven characters. `game-sim` has no player's character,
  and `net-scene` builds the first.
- That a server steps `field-500k` for `server-regions`' measure. The plan read that scene's
  parameters and not who moves its rows. It does, in the lane; no system of the scene moves a
  row, so the measure changes each row with a place once before it reads an unload.
- The shortage of hosted macOS runners is the coordinator's record of recent pushes, in no file.
  Row 323 records one run that was given every job, at `40a579d7`.
- Of the decisions log, D194's addendum and D195 to D197 were read whole, and at `2337c537`
  D195's addendum of 24 December 2026 and D194's sentence on lights. D1, D124 and D167 were read
  at their entries, and the other entries cited at the lines that name milestone 4. For the
  project review's pass D118 was read whole, and on main at `9f771d19` D154's and D194's addenda
  of 24 December 2026. For the answer to that pass's review, D121's note on its implementation,
  D131's bullet on a client's resync and D175's on the remote client were read at the sentences
  D199 replaces, in this tree and on main at `2865c66c`. For the answer to the review of that
  answer, D129's bullet on the diff was read at the clause D199 replaces, in this tree and on
  main at `2865c66c`.
- The sizes of section 3 are floors by the plan's rule. `net-facade` is the widest facade the
  project has asked for, now counted with a third round, and `net-pack` the lane most likely to
  pass ten.
- The sixth pass built nothing and ran nothing. Every figure of decision 5.16 is the trial's, from
  its four reports, its list of unseen runs, its logs and its branch's head, which merges into no
  tree. The table was checked against the reports, and no run was repeated. After the review of the
  second text the counts, the bursts and the sizes were read again from the logs, by a script of
  this planner's that reads and writes nothing. A log stops at a run's first eighty ticks and first
  forty sizes, so run 118's last 52 corrections have no tick here and its last 92 no size, and the
  largest size of a run that counts over forty is the largest of the forty.
- The rebuild's column for the clock. Its logs hold two clocks, neither with a stall, and the three
  stalls are from the trial's third report, cut 400 ticks after the stall.
- The rebuild beside the pair order. No run held both on the slow walk, the pressed join or the
  crates. What the two would count together is inferred from each alone.
- A steady pace between 1 and 4 m/s. The trial read none. Where between them the capsule's walk
  comes under the bound is not known, and `pair-order`'s list at 2 m/s is the first reading.
- That one join's bytes were unequal on 35,991 of 36,000 ticks after its two corrections. That is
  the review's reading of the trial's log and was not traced here.
- The lever through `lactose-net`. The trial ran the spike's own packer, input task, estimator and
  link, in one process. The first reading through the real network is `net-replay`'s.
- The patched order across platforms. The trial compared recorded streams on the M1 alone, in the
  pull request's modes. That the order is equal on linux-x64, windows-x64 and linux-arm64 is shown
  by the lane's first push and by nothing before it. Miri and the workspace's clippy were not run on
  the trial.
- The step's cost. The trial's machine was not quiet, and no cost above the noise is of two turns in
  three. The lane's figure is a steering figure, and `net-32` is the first reading that counts.
- The pressed joins. The eight first drawn said nothing, and the eight that count were drawn again
  after other results were seen, their boxes set on one join. They are weaker evidence than the
  rest, and `walkers` holds no box to read them on.
- What a correction that remains looks like. The logs size every one in tolerances and name no
  scalar, so thirteen tolerances may be 2.5 cm or 25 cm/s, and a crate's 121 may be 24 cm, 2.4 m/s
  or a turn. No type of the tree reports a correction's distance, and the blend is not built. How a
  burst of fifty in five seconds looks through a blend, nobody knows. `net-replay`'s record of each
  correction's tick and jump is the first figure, and `client-bin`'s blend the first sight.
- What it costs to hold the slow walk and the pressed join in milestone 4. The probe is one run and
  the decision three. The build's size is not known, and no candidate is known to hold the slow
  walk without a change of the library larger than section 8.2 allows or a loss at rest (section
  9).
- The bytes of a pair's memory, 144 a point and 56 a manifold. They are counted from the fields of
  the pinned versions and measured by nothing.
- That the recycled points dropped, with the impulses kept, would close nothing. That is reasoned
  from the runs of the opposite switch, two slow walks and one pressed join, and was not run.
- The sleep-state rule's figures under the lever. The 24.4 and the 59.8 were read on main's pair
  order.
- That a predicted claim works at all. The spike's claim systems run in the server's world alone.
- That the patch is a defect's mend in section 8.2's sense. That is the owner's ruling, and decision
  5.16 is written for the answer yes. For the answer that calls it no defect and allows it by name,
  the sentences that change are written with this pass's texts.
- The estimator's proof. That an estimator inside the facade's gain ends every pair's window in
  sixty frames, at one resync, is asked of `net-input` and shown by nothing. The spike's own did
  not, for four pairs of twenty-four, and three of the trial's eight stalls counted 20 to 32.
- `net-facade`'s seventeen corrections were read in its fourth round's hand-back, and against the
  merged READMEs where a sentence of this plan rests on one. What `net-transport` settled was read
  on main at `d0c2d1cf`, in D200's addendum and in `crates/net/README.md`. Its suite has passed on
  macOS alone, and what Linux and Windows keep of a wait of a millisecond is unread until CI's log
  after the push. What `net-api-m4` settled was read in its fix round's hand-back and on its branch.
  It has not merged, and that round may move a name or a figure.
- That `TagStats` can count bytes for one more relaxed add. That was read in
  `crates/core/src/alloc.rs` and measured by nothing.
- That eight frames wanted at once are the most the join budget brings inside 2 s. That is
  arithmetic over the frame's estimated size, as decision 5.2's times are, and it leaves 0.2 to
  0.4 s, about one resend's delay. How often 1% loss takes a join past 2 s at eight is not measured:
  the review's model, 2% to 26% of bursts at 49 kB a frame and 1% to 2% at 45 kB, is the review's
  own and was not run here. `net-pack`'s first figure is the first reading of the frame, and
  `swarm`'s short form the first of a join's time beside its resends. `session`'s 84 ticks of 120 at
  eight are the same arithmetic in ticks, and its first run is the first reading of them.
- That `pair-order` is nine runs. This planner's estimate, as `net-api-m4`'s seven was.

## 9. The owner's answers

The owner answered seven questions on 24 December 2026, through the coordinator, and took the
recommended option in each. Four were on the third draft. Two came after the check against
milestone 3's record, and one after the project review's pass.

| Question | The owner's answer | What it settles |
|---|---|---|
| Transport | "Our own, unencrypted" | Decision 5.7. The transport is the engine's own, over UDP and unencrypted. An encrypted session is a second backend from a library, decided before a build leaves the owner's machines |
| Server tick | "Most ticks, every join" | Decision 5.2. The tick's 99th percentile is under 16 ms, and so is every tick that applies a join or a leave, with the one repeat a held tick may earn |
| Corrections | "Both must pass" | Decision 5.4. The kinematic character and the dynamic capsule are each held to fewer than one correction a minute |
| The plan's size | "The full plan" | Section 3. `predict-claims`, `server-regions` and `save-paths` stay. The owner was told the floor of 171 runs and about 390 expected |
| The M1's gate | "Keep only KosmicKrisp" | Decision 5.12 and section 3's rules. MoltenVK leaves the M1's gate and KosmicKrisp stays. No lane is built for a `VkDevice` lost under MoltenVK, and that loss is first tested on a PC at milestone 5. The Vulkan step is run under MoltenVK by hand before the merge of a lane that changes a pass |
| `bin-report` | "Include it" | Decision 5.12. The lane is built, its six runs inside the floor, which was then 177 |
| A player who leaves | "Start fresh" | Decision 5.8. A leave or a timeout removes the character, a player who comes back starts as a new character where a new player starts, and a restart of the server is a new world. A reconnect inside the timeout keeps the character, which the question said. Keeping a character is milestone 5's, with the first state a player keeps |

The first three were this plan's questions and are kept below as it wrote them. The other four
were put by the coordinator: the fourth on the three lanes section 3 names as on no criterion's
chain, the fifth at step 8 of milestone 3's exit, the sixth on this plan's recommendation in
decision 5.12, the seventh on decision 5.8's sentence. Their words are the coordinator's. Those
of the seventh are given below as the coordinator reported them, and the others' are not in this
plan.

**The ruling on a player who leaves.** The project review's pass changed one thing a player
sees, and the owner was asked: "When a player leaves the server, or loses connection for too
long, what should happen to their character?" The owner chose "Start fresh (Recommended)", which
the question described so: "The character is removed from the world. When the player comes back,
they get a new character at the starting point. Restarting the server also starts a new world.
Keeping characters would be planned for milestone 5, when players may have something worth
keeping." The question also said that someone who reconnects quickly gets the same character
back, so decision 5.8's reconnect inside the timeout is something the owner was told. The option
beside it was a character found where its player left it. The owner was told its price as about
eleven runs beside about 410 expected for the plan. Eleven is a floor: the option is at least
eleven runs on the floor, then 179, and about 25 expected, with where a return joins still to be
designed (decision 5.8). The coordinator corrects the figure in words, and the ruling stands on
what the option is. The owner was also told the floor in text: 179 runs where they had been told
177, with the expected count still about 410.

**Told, and not ruled on.** Before the questions the coordinator told the owner, in text, that
the server's speed is read on the M1 alone, with its x86-64 half "not measured yet" and
carried to milestone 5, and that player profile portability, the overload ladder and the claim
policy go to milestone 5. The owner raised no objection. These are this plan's own choices,
which the owner was told of. They are no ruling of the owner's, and D199 records them so. The
paragraph this plan wrote for that telling is kept below. The words the owner read were the
coordinator's.

> Two things are settled in the plan and are not asked below. First, the server's speed is
> measured on the Apple M1 only. The server will ship for Linux on Intel and AMD processors,
> no such machine is at hand, and a shared hosted machine cannot give a timing anyone should
> trust. So that half of the first criterion is recorded as not read and is carried to
> milestone 5. It is not called met. Second, three pieces the documents placed at milestone 4
> move to milestone 5. Carrying a player's profile from one host to another needs a proof of
> who a player is, which this milestone does not build. The steps a server takes to shed load
> when it falls behind are measured by nothing in this milestone, and the first of them waits
> on game systems. The rules for which player controls a thrown object are decided here, from
> a short experiment, and built there, since this milestone's world holds nothing a player can
> pick up. None of the three moves costs one of the milestone's criteria. If you disagree with
> any of this, say so with your answers, and the plan is revised before any lane starts.

**Told after the answers, and not ruled on.** This plan's third pass (decision 5.15) changes how
criterion 3 is read, and the coordinator told the owner so in text: if, in the middle
of play, the server has to send a player its whole view of the world again, that now counts as
one of the corrections criterion 3 limits to fewer than one a minute, even if nothing on screen
jumps. It is stricter than the reading the owner answered on, and it is this plan's choice and
no ruling. The same pass moved the floor to 181 runs and the expected count to about 415. The
owner had been told 179 and about 410, and was told the new figures in the same text.

**Answered on 25 December 2026: the order of a pair is a defect.** The owner answered the first question below
with its first option, "Yes, a defect". Lane `pair-order` builds as section 3 has it, and D203
merges as it was written.

**Answered on 25 December 2026: the slow walk and the pressed join are ruled on at the exit.** The owner
answered the second question with its first option, "Decide at the end". Milestone 4 goes on as
planned, both cases and the size of every correction are recorded, and "not met" stays open.

**Asked after D203's second text.** Two questions are the owner's, and the coordinator puts them one
after the other, in two calls: the first now, and the second once the first is answered, since the
second's figures are the first answer's. Neither is decided here. Each is written as the three older
ones below are, a question and its options with the recommended one first, for a reader who knows no
engine. Their words are those of the review of this pass's mended text. It found every number right,
and several sentences true only under a condition they did not state: that three of eight runs with
a stall still miss, that the rebuild was read in 23 runs of the 88, that one walking pace was tried,
and that the player slides on a slope and not on the flat.

The first is whether the order of a pair, which follows the history of the library's memory, is a
defect in section 8.2's sense (decision 5.16, which holds the case for and the case against). On its
first answer lane `pair-order` builds as section 3 has it. On its second the lane builds the same,
and the coordinator applies the amendment of section 8.2 and the replacements that go with this
pass's texts, for the sentences that are written for a yes. On its third the lane builds the rebuild
that a world asks for, and decision 5.16 says what follows.

```json
{
  "questions": [
    {
      "header": "Library fix",
      "question": "Our physics library decides which of two touching objects comes first by where each sits in its memory. A server and a player who joins late store them differently, so in our trials a running character was corrected up to 807 times in ten minutes, where the limit is nine. Sixteen changed lines in our copy of the library would order them by the engine's own identifiers instead: at most seven corrections, in 88 trial runs. Our rule allows a change to a library only to mend a defect, never to add a feature. The case for calling it a defect: our rules forbid storage order from deciding a result, and here it does. The case against: the library does what its authors promise, our own design had accepted this behaviour, and a new ordering can be read as a new feature. Whichever you choose, a slow walk, pushed crates and the moments after a half-second freeze of the player's game still go over the limit in some runs. Is this a defect?",
      "multiSelect": false,
      "options": [
        {
          "label": "Yes, a defect (Recommended)",
          "description": "The change goes in. You report it to the library's authors, and we carry it in our copy until they take it, perhaps for good. Later cases could be argued the same way."
        },
        {
          "label": "No, but allow this one",
          "description": "The same change goes in, as one named exception to the rule. The rule itself stays as it is, and the next case of this kind returns to you."
        },
        {
          "label": "No: rebuild instead",
          "description": "The test world's physics is rebuilt every five seconds. That world holds no stacks, so it works there: it passed the same test in the 23 runs tried. In trials it also held a join pressed along a wall, which the changed lines do not, and corrected pushed crates less. But resting stacks shift and tall ones fall, so a game that has stacks cannot use it."
        }
      ]
    }
  ]
}
```

The second is whether milestone 4 must fix the slow walk and the pressed join, or the owner rules at
its end whether they may wait for milestone 5 (decision 5.4). It is the question the reading of
criterion 3 could not settle for itself, since a reading looser than a criterion's words is the
owner's to allow. Its first answer is no leave to end with the two cases owed. It puts the ruling at
the exit, and "not met" stays open there. What a "not met" costs at that point is in the option's
words: the fix is still to be built, and the measurements run again. The second half was the
review's inference from D165. This plan had not said it, and section 7's step 8 now does. The
question's figures are the pair order's. If the first question's answer is the rebuild, the second
is written again before it is put, with D203: the route's 23 runs, a slow walk that missed in three
runs of eight with up to 42, and the pressed join held. The plan offers no third answer that
restates the criterion now. The figures a restatement would stand on are the trial's and not yet the
milestone's, and the sentence that would write it stays held (decision 5.4).

```json
{
  "questions": [
    {
      "header": "Slow walk",
      "question": "The third criterion limits how often the server corrects a lone player crossing fixed ground: less than once a minute. The milestone's test runs its route at four metres a second. In our trials, with the library fix, that pace held in all 88 runs without a freeze. Three of eight runs in which the player's game froze for half a second went over, from a separate cause that other planned work must mend. Two more cases are a lone player on fixed ground, and they miss in some runs. A walk at one metre a second, the only steady walking pace tried, missed in four runs of eight, with up to 26 corrections in ten minutes. A player who joins while pressed along a wall missed in five of eight, with up to 50. The corrections mostly come in bursts, many within a few seconds. So a test at running pace alone is looser than the criterion's words. No fix we have tried holds the slow walk without breaking something else. Must milestone 4 fix these two cases, or will you rule at its end whether they may wait for milestone 5?",
      "multiSelect": false,
      "options": [
        {
          "label": "Decide at the exit (Recommended)",
          "description": "Milestone 4 goes on as planned. Its test also records the slow walk and the size of every correction, and the library fix's own test records the pressed join. At the exit you rule, with those figures, whether the criterion is met as restated or not met. If not met, the fix is still to be built and the measurements run again."
        },
        {
          "label": "Milestone 4 must hold them",
          "description": "Both cases become tests the milestone must pass, and it waits for them. That adds an experiment of one agent run, a decision of about three, and a fix not yet found, of unknown size. The one change known to hold both makes a player standing on a slope slide."
        }
      ]
    }
  ]
}
```

**What "milestone 4 must hold them" would add.** The sizes below are this planner's, by section 3's
rule, and "not known" is written where nothing sizes a thing.

- *Two tests with a bound.* `net-replay`'s walk at 1 m/s is held to fewer than ten where it is
  recorded. The pressed join needs a static box to press along, and `walkers` holds none. Either the
  scene gains one, which moves its cooked packs and its recorded streams, or the bound is held on
  the trial's scene in `pair-order`'s list. Which, is the decision's. Not sized.
- *A probe, one run.* The recycled points dropped and the impulses kept, on the slow walk: the one
  candidate unread (decision 5.16).
- *A planner's decision, three runs.* It is D203 a third time, and it goes to a reviewer.
- *A build, not known.* No candidate is known to hold the slow walk and keep play. The pair's memory
  sent with a claimed body's rows is the one that would make the two ends equal. It was never built
  or run, so that it holds either case is reasoned and not measured. It amends the frozen
  `PhysicsBackend`, changes the wire and the packer of `lactose-net`, and needs a way to write a
  pair into the library's narrow phase. That last is a change of the library's interface, which
  section 8.2 admits as no patch: a decision on the dependency and a further ruling of the owner's.
  No fewer than an architect's round and two lanes, and not known beyond that. Contacts started cold
  for a claimed body hold both cases, 1 at the most in each, and make a player standing on a slope
  slide and stacks fall. The impulses dropped alone read 2 on the one pressed join read and 11 and
  22 on the slow walk. The rebuild holds the pressed join in a world with no stack and misses the
  slow walk in three runs of eight.
- *The order.* All of it is on criterion 3's chain: it merges before `net-replay`'s traversals and
  `predict-budget` read the criterion, and the measurement commit waits for it.

So the floor rises by four runs and a build of unknown size. The pressed join is the smaller half:
the rebuild held it in all eight runs, in a world with no stack. Nothing the trial ran held the slow
walk and kept play.

**Told with the questions, and not ruled on.** The sixth pass changes what the plan builds and says
what criterion 3's reading does not hold, and the coordinator tells the owner in text. The fifth
pass's paragraph, which described a rebuild every five seconds, was written for the telling and is
replaced by this one:

> The fix the plan chose for the physics character did not survive its review. Rebuilding the
> physics every five seconds makes stacks of resting objects creep and fall. A trial then found the
> cause more exactly. The physics library orders two touching objects by where they sit in its
> memory, and the server and a late joiner store them in different places. Sixteen changed lines in
> our copy of the library order them by the engine's identifiers instead. In 88 ten-minute trial
> runs on the test route the character was then corrected at most seven times, where the limit is
> fewer than ten and the worst run before was 807. Nothing at rest moves, nothing is sent over the
> network and nothing is rebuilt. Whether our rule on changing the library allows those lines is
> your ruling, asked in the first question.
>
> The rebuild is not simply the worse fix, and you should know where it does better. On the test
> route the two are alike in the 23 runs read of the rebuild. On a join pressed along a wall the
> rebuild held the limit in all eight runs, where the new fix missed in five. On pushed crates it
> was corrected less, at most 30 times against 132. On a slow walk its worst run was worse, 42
> against 26, and its total over the eight runs lower, 82 against 109. It is not taken for one
> reason. In any world that turns it on it wakes everything at rest, stacks creep and tall ones
> fall, so it can serve the test world, which holds no stacks, and no game that has them. The two
> fixes were never tried together.
>
> Four cases stay over the limit in some runs with the new fix in: walking slowly, at one metre a
> second; joining while pressed along a wall or a post; pushing crates; and the moments after a
> half-second freeze of the player's game (three runs of eight, a separate cause that other planned
> work must mend). No steady pace between one metre a second and four was tried. The third criterion
> says "solo traversal over static geometry". The milestone's test runs its route at four metres a
> second, and in the trial that pace held in all 88 runs without a freeze. The milestone's own test
> has not run yet. A slow walk and a pressed join are traversal over static geometry too. So a test
> at that pace alone is looser than the criterion's words. The most the milestone's reviewers may
> say of it is "met as restated", and a restatement is your ruling and not theirs. That is the
> second question. The test also records the slow walk, held to nothing, with the size of every
> correction, and the library fix's own test records the pressed join.
>
> What is left comes in bursts. In most of the runs that miss, a slow walk takes ten to eighteen
> corrections within a few seconds. A join pressed along a wall takes up to fifty in its first five
> seconds. Apart from the one every join makes, each is up to about thirteen times the smallest
> difference the engine corrects. Pushed crates reach more than a hundred times it. How that looks
> is not known, since the smoothing is not built. It is now to be built for a burst and not for a
> single nudge. The one change the trial found that holds the slow walk and the pressed join makes
> a player standing on a slope slide and stacks fall, so it is not taken.
>
> The lane that builds the fix stays nine agent runs and the floor stays 192. The trial, this second
> decision, its two reviews and its two mendings cost about nine runs more, about eighteen in all,
> one over the ten to seventeen you were told. One other limit follows from the network's design as
> merged. The server sends the whole world to four players at a time and the rest wait their turn,
> whether they are joining or being sent it again. So the two-second limit on joining holds while no
> more than eight are waiting for it at once, and both tests of joining keep to that. Eight leaves
> almost no room for a lost packet, and if the first runs show a join going over for that reason the
> test it happened in keeps to four and you are told. The rules for which player controls a thrown
> object are corrected, and are still built in milestone 5. Two reports to the physics library's
> authors are yours to send: the ordering, and a smaller leak the first experiment found.

Two reports go upstream, and section 8.2 makes both the owner's. The first is the order of a pair,
with the patch behind it on either answer that keeps the patch. The second is the solver colours
`NarrowPhase::remove_collider` leaves taken, with no patch behind it, since the adapter gives them
back (decision 5.16). The texts are the coordinator's, beside the rows that carry the two.

The three questions as this plan wrote them, each answered by its first option:

```json
{
  "questions": [
    {
      "header": "Transport",
      "question": "Milestone 4 builds the network: nothing in the engine sends a packet yet. One choice is yours. We can write the part that carries packets ourselves and leave it unencrypted for now, or adopt a library that encrypts. No build leaves your machines in this milestone either way, so nothing is exposed yet. All three choices share one weakness: a hostile packet that crashes the server or fills its memory. In 2026 the two libraries published sixteen security flaws between them, most of that kind, and ours would be new code that few people read. What should carry a session?",
      "multiSelect": false,
      "options": [
        {
          "label": "Our own, unencrypted (Recommended)",
          "description": "We write it: 17 agent runs, already planned. Its packet readers are required not to crash the server; a second reviewer and automated hostile input attack them, but nothing proves they hold. Nothing is hidden: anyone on the network path can read a session and pose as a player. A recorded rule keeps builds on your machines until encryption is decided; adding it then costs about 12 to 15 runs."
        },
        {
          "label": "Small library, shared key",
          "description": "A small library (the netcode design) encrypts every packet under a key the host gives its players. 5 more runs, twelve added packages. In 2026 three serious flaws in the design's reference version could break its encryption. A report that two of the three, and two newer flaws, also affect the main version has gone unanswered by its author since October. A one-person copy fixed those four; the third is unknown."
        },
        {
          "label": "Widely used encrypting library",
          "description": "The most used choice (QUIC). 10 more runs, forty added packages, a C-language compiler for every platform we build, and part of our design rebuilt around it. Eleven security flaws in 2026, mostly a stranger crashing the program or filling its memory; each one checked was fixed the day it was published. If strangers will ever join, its total cost is about that of the first option plus encryption later."
        }
      ]
    },
    {
      "header": "Server tick",
      "question": "The first criterion says the server must finish each step of the simulation, called a tick, in under 16 thousandths of a second while thirty-two clients join and leave. It does not say how many of a ten-minute session's 36,000 ticks. The plan reads it two ways together: 99 ticks in every 100 are under the limit, and so is every tick that handles a join or a leave, about 224 of them. The clients are network-only stand-ins, because thirty-two full game clients cannot run on the one Apple M1 beside the server being measured; one full client also joins beside thirty-one stand-ins. Is that the right reading?",
      "multiSelect": false,
      "options": [
        {
          "label": "Most ticks, every join (Recommended)",
          "description": "As described. A slow tick away from any join or leave is recorded and does not fail the run. If one join or leave tick runs over the limit, and the server's own record shows its threads waited for a processor at least as long as the overrun, the session is run again; a second such tick, for any reason, fails it. Cost: at most two repeated ten-minute runs."
        },
        {
          "label": "Every tick under 16 ms",
          "description": "All 36,000 ticks must be under the limit, with the same rule: one slow tick that the record puts down to waiting for a processor earns a repeat, and a second fails. Simpler to state and stricter. On a machine that is also the development machine, a pause anywhere in ten minutes costs a repeated run, and two pauses fail a server that may be sound."
        }
      ]
    },
    {
      "header": "Corrections",
      "question": "The third criterion: a lone player crossing fixed ground, on a connection with a tenth of a second of delay and 1% of packets lost, is put right by the server less than once a minute. One test character is placed on the ground by measuring straight down and never uses the physics engine. The other stands by physics contact: the harder case, the only one that tests physics. An earlier experiment put the physics character at 0.1 corrections a minute on a steady clock, and at 1.0, the limit, when the player's clock ran slightly slow, woke late and froze once. Nine of those ten corrections came around the freeze. Corrections in and just after it are counted apart, since the criterion's connection never freezes. Which character must pass?",
      "multiSelect": false,
      "options": [
        {
          "label": "Both must pass (Recommended)",
          "description": "Both characters must stay under one correction a minute. No extra cost if they pass, since both are measured anyway. The risk is the physics character, which sat at the limit in the unsteady-clock test. If it fails, the likely fix, sending the server's physics state to a player who joins, moves from milestone 5 into this one: roughly 10 to 17 more runs, and the milestone waits for it."
        },
        {
          "label": "Simple character only",
          "description": "Only the character placed by measuring down must pass; the physics character is measured, recorded and held to nothing. Physics then cannot delay the milestone. A fault in predicting physics would show at milestone 5 instead, under a real game, where it costs more to find, and this criterion would pass without testing physics at all."
        },
        {
          "label": "Physics character only",
          "description": "Only the physics character must pass: the strictest reading, with the same risk and cost as the first option. The simple character is still measured and recorded. The crowd and the thirty-two-client session use the simple character either way."
        }
      ]
    }
  ]
}
```
