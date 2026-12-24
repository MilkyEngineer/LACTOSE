# Milestone 4 plan: Network

Status: first draft, not approved and not on main. Written at main `a8bf5bc4`, architecture
revision 3.5, on 24 December 2026, before milestone 3's exit closes: lane `metal-loss` is in
review, the four files of the record are not read, and steps 3 to 8 of that exit follow
(`docs/plans/milestone-3.md`, section 7). Nothing of this plan reaches main before that exit
closes, and no lane starts before then. Where a decision rests on a figure of the record or on an
answer of the exit, decision 5.12 names it and says what the plan does on either side. This plan
maps each milestone 4 criterion of architecture section 22, what sections 19 and 22.1 leave to
milestone 4, and every `docs/verification.md` row that gates milestone 4, to a lane, the
coordinator or the owner. It orders the lanes and takes the decisions that order needs. It carries
architecture revision 3.6 and proposes two `docs/decisions-log.md` entries and the verification
row text that goes with them (section 6). Section 8 says what it could not verify. Section 9
holds the three choices that are the owner's.

What the tree holds at `a8bf5bc4`, read from the code:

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

- A verification row is cited by its line number in `docs/verification.md` at `a8bf5bc4` and by
  its opening words, since line numbers move.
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
  on 24 December 2026, most macOS jobs of the last pushes were never given a runner.
- "The session" is the workload of decision 5.2, "the link" its injected latency and loss, and
  "the swarm" the thirty-two simulated clients of decision 5.1.
- "Not read, and carried to milestone N" is D197's wording for a criterion no machine at hand can
  read. Nothing so marked is called met.

## 1. The criteria

Section 22 gives milestone 4 three criteria. D153 places the networked client and the server
binary here. Decisions 5.1 to 5.5 say how each is read.

| # | Criterion | What proves it | Machine | File or run | Closed by |
|---|---|---|---|---|---|
| 1(a) | Thirty-two clients join and leave under injected latency and loss, each converged within 2 s, as ticks | A recorded test, `session`, in `lactose-app`'s integration target: the server and thirty-two client ends of `lactose-net`, each with a replicated world, in one process over the link, joining and leaving by a seeded script. Every join converges within 120 ticks, by the hash of the client's replicated rows against the server's rows of its relevance set. The server's hash, each client's and a hash of every datagram are recorded under SOUR | CI's three platforms and the M1's merge gate, compared by architecture mode | The nightly's `sour` jobs, and the pull request's if its job holds its budget (decision 5.6) | `hold`, the last lane the test needs |
| 1(b) | The server tick under 16 ms | `net-32`: the server binary in release and the swarm in a second process, UDP over loopback, ten minutes. The tick's 99th percentile is under 16 ms, and the tick less its step is under 9 ms at the same percentile (decision 5.2) | The M1, in its quiet window. On x86-64: not read, and carried to milestone 5 (decision 5.5) | `docs/results/net-32-apple-m1-<date>.md` | `swarm`, then the quiet window |
| 1(c) | Each joining client converged within 2 s, on its own clock | The same run: at least 128 joins, each timed from the bot's first datagram to its first frame applied over a whole baseline of its relevance set; the longest is under 2 s. A whole client's join, with its regions loaded from its pack, is timed ten times in `net-solo` and held to the same | The M1 | `net-32` and `net-solo` | `swarm`, `client-bin` |
| 2 | A recorded server session replayed on aarch64 hashes equal | The server binary's journal of a session with eight bots, 3,600 ticks, written on linux-x64 with the world hash of every tick, and replayed from its start on aarch64: equal at every tick. In process, `journal`'s recorded test replays one from its start and from a checkpoint taken with contacts live (row 116) | Recorded on CI's linux-x64 runner, which is an x86 recording (decision 5.3). Replayed on a hosted aarch64 runner nightly and on the M1 at the exit | The nightly's `session` jobs; the M1's replay of that run's artifact, its run id in the row | `journal`, `session-ci` |
| 3 | Solo traversal over static geometry at 100 ms round trip with 1% loss: fewer than one correction a minute | `net-solo`: the server binary and one whole client, both worlds, in two processes over the link, the player's character walking `walkers`' cooked terrain across at least eight region borders for ten minutes. Fewer than ten reconciliations that re-simulate, counted from convergence, in each of three runs. `net-replay` holds the same traversal in one process, on the server's clock and under the spike's clock script, with the same bound outside the script's one stall (decision 5.4); its count is a function of its seeds | The M1 for `net-solo`. The M1 and CI's x86 runners for `net-replay`'s count, which is no timing | `net-solo`, `net-replay`; `net-replay`'s short form is a recorded test | `client-bin`, `predict-budget` |

| Delivered (section 22, and sections 19 and 22.1) | The proof it owes | Closed by |
|---|---|---|
| `net`, with its transports | `lactose-net-host`'s conformance suite passed by the UDP transport on the three CI platforms, which freezes `net-host` (section 20) | `net-facade`, `net-transport` |
| Interest management | A client is sent no entity outside its relevance set, and an entity that leaves the set is released within a bounded number of updates: tests of `lactose-net` against the models in `crates/net-host/tests` | `net-pack` |
| Bandwidth prioritisation | A client's bytes a second never pass its `SendBudget`, and under a budget a tenth of what its set needs every entity is still updated within a stated interval | `net-pack` |
| Reconciliation | Criterion 3, and the spike's four scenes re-based on `lactose-net` and read against the baseline file (row 164) | `client-worlds`, `predict-budget`, `predict-claims` |
| Resync | A client cut off for five seconds, and one that reports an asset failure (section 14), each asks for a resync and converges within criterion 1's bound: recorded | `net-client`, `server-net` |
| Late join | Criterion 1 | `server-net`, `hold` |
| Client and server `app` | `lactose-app-server` runs the session on linux-x64 in CI on every pull request, in a short form. `lactose-app-client` joins it and draws both worlds on native Metal, in the M1's window tests | `server-bin`, `client-bin` |
| SOUR architecture mode on every PR | The `sour (architecture)` job on every push, with an aarch64 leg (decision 5.6) | `sour-arch` |
| The Haswell-masked run (section 8.3) | A nightly job whose baseline hashes equal linux-x64's | `haswell` |
| Network drop, reconnect, disk full and corrupt save each have a defined path (section 19) | `ErrorPolicy::MILESTONE_4` in `lactose-app`, and one test for each path | `server-net`, `client-bin`, `save-paths` |
| Player profile portability between hosts (section 22.1) | Re-gated to milestone 5 (decision 5.11) | This plan |

## 2. The verification rows

Every row whose gate names 4 at `a8bf5bc4`, and the two others this plan reads.

| Row | Opening words | Owner | What closes it |
|---|---|---|---|
| 44 | Directory fsync after a rename (D130) | `save-paths` | The disk-full path treats a failed directory sync as content in place with its durability unknown, by a test through the pool's hook. The file systems still unmeasured stay open at 5 |
| 61 | Player portability between hosts | This plan | Re-gated to 5 (decision 5.11) |
| 77 | Two section 5.2 and 9.7 features are not in the ECS facade | This plan | `decimate` re-gated to 5 with the ladder's climb (decision 5.11) |
| 85 | `lactose-sim` (D118) is implemented and reviewed | `session-ci` | The x86 reading of the hash's cost: a hosted runner's figure is recorded as a runner's, and the bare-metal one is carried to 5 |
| 90 | Float `%` inside the boundary | `sour-arch` | `clippy::modulo_arithmetic` and the two `disallowed-methods` in every boundary crate, held by `cargo xtask boundary`, with fixtures |
| 97 | `REDUNDANT_SAMPLES = 8` | `net-input` | The input packet's size after delta coding, against the client's upstream budget the facade states |
| 99 | `lactose-net-api` is implemented (D121 addendum) | `swarm` | The gather's span in `net-32`. The session's gather is small, so the iterator is decided at the game's weight: the decision is re-gated to 5 with the figure |
| 101 | `net`'s packer must send a claimed spawn whole | `net-pack` | A test in which the frame of the input tick carries the spawn whole |
| 102 | Region resources mutated after relevance | This plan | Re-gated to 5: decided before a game predicts an owner's despawn or region move, as the row says |
| 104 | The client's replicated world steps once per server tick | `client-worlds`, `hold` | The catch-up after a stall is measured against the frame and decided; readiness is `SessionEvent::Ready`, journaled |
| 109 | The boundary build ID hashes every vendored directory | `server-net` | `lactose-app` computes the ID; a test prints it and architecture mode holds it equal on every platform |
| 111 | `cargo xtask vendor`'s structural scan | `sour-arch` | The unit cases, since that lane is the one in `tools/xtask/src` |
| 112 | The reconciliation tolerance (D124) | `predict-budget`, `predict-claims` | The defaults re-set from `net-replay`'s `absorbed` figures; the doubling after the sleep-state rule |
| 113 | Solver history departure in the prediction world | `predict-claims` | The trigger named by the spike, then the decision |
| 114 | A claimed body's sleep state | `predict-claims` | The rule, decided with the claim policy `server-net` builds |
| 116 | The journal checkpoint's physics snapshot (D124) | `journal` | `Journal::services`, the snapshot's byte form, and the replay test |
| 120 | Whole-component records against a field-level diff (D129) | `net-pack` | The relevance message's size on the session, and the decision from it |
| 129 | Windows pack reads (D130) | The coordinator | Read at a PC's first session if one is at hand before the exit; otherwise not read, and carried to 5 |
| 133 | The store's frame-entry rule | `client-worlds` | Read again where `lactose-net` drives relevance, by test |
| 136 | `Server::relevance` on a background task | `server-net` | The task, the resync's reason in `ClientOutput`, and `Server::forget`, which drops the binds |
| 137 | SILO's load call against section 5.1's 0.5 ms slice | `hold` | A region that arrives late holds the player at the border, by test; the 1 MiB half stays with the cook's bound |
| 141 | Mount cost (D136) | `session-ci` | Linux: the server binary's mount beside its stepping world on the hosted runner, a runner's figure. Windows: not read, and carried to 5 |
| 146 | The lookup path's linearisation point (D136) | `session-ci` | As row 85 |
| 147 | The Haswell-masked linux-x64 run of architecture mode | `haswell` | The nightly job, its cost and its first comparison |
| 148 | A prediction world holds at most 64 fixed colliders | `predict-budget` | The quiet reading of a slot's take over a bound collision, and the count of awake bodies |
| 156 | `lactose-net-host` ships no conformance suite | `net-facade`, `net-transport` | The suite, and the UDP transport's run of it |
| 157 | A region the server holds `Frozen` with its table published | `net-facade`, `net-api-m4` | The mode variant, decided in the facade and built before the packer |
| 159 | Transient presence on the wire (D141) | `net-pack` | The statement kept, its size and the gather's reads at a region load |
| 160 | Binds across a save (D142) | `save-paths`, `server-net` | Part (2) with the corrupt-save path, part (3) with `Server::forget` |
| 163 | The slot's record (D143) | `predict-budget` | Decided where the ring's depth is sized |
| 164 | The netcode spike's baseline is result file `spike-net` | `client-worlds` | Read, not closed: `net-replay`'s eight re-based replays are compared with it |
| 169 | The frame re-simulation budget has no figure | `predict-budget` | The budget, its statistic, the derived depth and the ring's memory (decision 5.13) |
| 192 | A pass system leaves the world hash as it found it (D152) | `net-api-m4` | The gather's half of the test |
| 198 | `lactose-net-api`'s `GatherState` is inserted | `net-api-m4` | The crate-private newtype, its accessor and the registration test |
| 202 | Device-lost recovery (architecture section 19) | `vk-loss`, or this plan | A lane if MoltenVK stays in the M1's gate; otherwise re-gated to 5 (decision 5.12) |
| 204 | The prediction world's copy of the local player | `client-worlds`, `client-bin` | The shadowing for extract and the slot table, by test and in the window test |
| 205 | `cargo xtask boundary`'s check of what a world registers | `net-facade` | Where the client's `impl StagedState` sits |
| 232 | A frame that waits, for a region | This plan | Re-gated to 5: no shown server with clients is built (decision 5.11) |
| 288 | A step of the store is setup and teardown | `server-regions` | A load that enters over several steps is decided from that lane's measure |
| 289 | `AssetResidency::pinned` builds a hold's table | `session-ci` | As row 85 |
| 292 | A hold is on an `AssetSet` and follows the current version | `client-worlds` | Whether `AssetResidency` gains a hold on an exact `VersionTable`, decided by the first caller |
| 302 | A streamed region's bodies leave the solver | `predict-budget` | Section 15.5's fourth test for one region, in the traversal |
| 317 | What outlives a region under no budget (D194) | `server-regions` | Read on a ten-minute server with thirty-two anchors |
| 318 | The host budget against what is no region's (D194) | `server-regions` | The server's share, set by the binary that sets the tag |
| 319 | The regions budget for more than one anchor (D194) | `server-regions` | The server's two numbers |
| 321 | The step in which regions leave, and a step on a device (D194) | `server-regions` | The bound on the regions a tick lets go, or the figure that shows none is needed (decision 5.10) |

Row 100, `lactose-predict` is implemented, is Done. The visual blend of a correction, which
`crates/presentation/README.md` leaves to milestone 4, is `client-bin`'s.

## 3. The lanes

Two tracks run side by side, since two builders at a time fit the M1's disk. A track holds one
building agent at a time, a lane or its reviewer. Design is Fable and a lane is Opus. Review round
1 is `reviewer`, with the second reviewer the table names.

**Track N: the network, then the binaries.**

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `net-facade` | `architect`. `lactose-net`'s facade: the server end and the client end, the network thread and its staging queues, the packer and the receiver, the reliable ordered channel, the input queue and its jitter window, the clock estimator, the UDP, loopback and impaired transports. In `lactose-net-host`: the `Transport` conformance suite, the byte form of every wire type, the cookie exchange of decision 5.8, `JoinAccepted`'s entity and player key, the interpolation of a phase. Decides rows 157 and 205. With `reviewer-concurrency` | The owner's answers to questions 1 and 2 | Rows 156, 157, 205; the suite compiles against the loopback sketch | 7 |
| `net-transport` | The UDP transport over the standard library's socket, the loopback pair, the impaired wrapper that delays and drops by a seed, the cookie exchange, the caps, the network thread. With `reviewer-concurrency` | `net-facade` | The suite passes on three platforms; a server sends nothing larger than it was sent before the cookie returns; `net-host` freezes | 8 |
| `net-wire` | The byte encodings and their round trips, the reliable channel with fragmentation and delivery acks, a corpus of malformed datagrams that CI replays | `net-transport` | Every type round-trips; no input makes a parser read past its datagram or allocate beyond its bound | 7 |
| `net-pack` | The server's sender: relevance sets, the priority accumulator, the per-client mirror, delta coding against the acknowledged tick, a claimed entity whole, the full frame of a join or a resync, region relevance with its digest. With `reviewer-concurrency`; a third round expected | `net-wire`, `net-api-m4` | Interest management and prioritisation of section 1; rows 101, 120, 159 | 10 |
| `net-client` | The client's receiver: decode to `StagedFrame`, the inbox, the resync request, the interpolation buffer's writer. With `reviewer-concurrency` | `net-wire` | The receiver against the model packer; resync of section 1 | 8 |
| `net-input` | Both ends of input: the packet of eight samples, the server's per-client queue, the jitter window, substitution, the client's clock estimator. With `reviewer-concurrency` | `net-wire` | Row 97; an input reaches the tick it names or is substituted, never applied twice | 8 |
| `server-net` | `lactose-app`'s `Server` over `lactose-net`: the staged buffer handed to the packer, relevance on a background task, joins, leaves, timeouts and `Server::forget`, the handshake's three values, the join cap, the network-drop path. With `reviewer-concurrency` | `net-pack`, `net-input`, `session-design`; `server-regions` merged | Rows 109, 136, 160 (3); a leave returns every table to its size | 8 |
| `server-bin` | `lactose-app-server`: the binary, its configuration, the journal on, its place in `crate-tiers.toml` and `[feature_roots]`, a short session on every pull request | `server-net`, `journal` | The binary runs the session's short form on linux-x64 in CI; the denylist holds | 7 |
| `client-worlds` | `Client` holds the replicated world beside the prediction world, built by `build_client` from the hook; streaming in a client world from the tables it is sent; the spike's four scenes re-based on `lactose-net`, with the spike's own packer, input task, estimator and link deleted. A third round expected | `net-client`, `net-input`, `session-design` | Rows 104 (catch-up), 133, 164, 204, 292; `net-replay`'s eight replays | 9 |
| `hold` | The readiness hold: `SessionEvent::Ready` in `lactose-sim`, the server's hold at a border, the client's acknowledgement once its region is loaded | `server-net`, `client-worlds`, `net-scene` | Criterion 1(a)'s `session`; rows 104 (hold), 137 | 7 |
| `client-bin` | `lactose-app-client` connects: the network thread, both worlds through one render side, remote entities from the interpolation buffer, the blend of a correction, reconnect. `net-solo`. With `reviewer-gpu` | `client-worlds`, `hold` | Client `app` of section 1; row 204; the reconnect path | 8 |
| `predict-budget` | The ring's depth from the re-simulation budget, the slot's record, prediction over a bound collision, the tolerance's defaults, the traversal in `net-replay` | `client-bin`, `net-scene` | Criterion 3; rows 112, 148, 163, 169, 302 | 7 |

**Track S: CI, the session's pieces, and what waits on nothing of the network.**

| Lane | What it does | Needs | Proof it owes | Runs |
|---|---|---|---|---|
| `sour-arch` | Architecture mode on every pull request (decision 5.6), the float `%` lint, the unit cases of `cargo xtask vendor`'s scan. A workflow change, pushed alone | Nothing | Rows 90, 111; the job's time on each leg | 7 |
| `net-api-m4` | `lactose-net-api`: `RegionChange`'s mode variant, `GatherState` under a private newtype, the gather in a `SystemSet`, the gather's half of the pass test | `net-facade` | Rows 157, 192, 198 | 5 |
| `session-design` | `architect`. What `lactose-app` and `lactose-sim` gain: the journal's byte form, its writer, reader and replay driver, `Journal::services`, `SessionEvent::Ready`, `Server` with clients and `Server::forget`, `Client` with two worlds, how `app` computes the boundary build ID, `ErrorPolicy::MILESTONE_4`, who a returning player is (decision 5.8) | `net-facade` | The facade; the decision text for rows 104, 109, 116 | 6 |
| `journal` | `Journal::services` and the physics snapshot's byte form, the journal's bytes, the writer on the IO pool, the reader, the replay driver in `lactose-app`, `cargo xtask session replay`. Crosses four crates; a third round expected | `session-design` | Row 116; criterion 2's test in process | 9 |
| `save-paths` | The disk-full and corrupt-save paths in `lactose-app`'s policy, and what a damaged section binds | `journal` | Section 19's two paths; rows 44, 160 (2) | 7 |
| `server-regions` | A server with thirty-two scripted anchors in the headless binary: what a resident region and a step that takes one in or lets one go cost it, the server's two budget numbers, the host budget's share, and the bound of decision 5.10 if its figure asks for one. A third round expected if the bound is built | `save-paths` merged | Rows 288, 317, 318, 319, 321; result file `server-regions` | 9 |
| `net-scene` | `game-sim`: a player's character moved by its input over the terrain's collision, in the walk's form (decision 5.4), its session applier, and the seeded routes the swarm and the traversal walk | Nothing | A recorded test of thirty-two characters walking their routes; the routes cross every border of `walkers` | 7 |
| `haswell` | The Haswell-masked run, nightly, over the baseline of the recording tests | `sour-arch` | Row 147 | 5 |
| `predict-claims` | A spike that names what makes a client's solver history depart and reads the claimed body's sleep state, with a result file; the planner's decision from it; the lane that builds the decision. Off every criterion's chain | The spike nothing; the lane `server-net` | Rows 112 (the doubling), 113, 114 | 17 |
| `swarm` | `tools/swarm`, package `lactose-swarm`, a leaf: the bots of decision 5.1, and `cargo xtask measure net-32` | `net-client`, `net-input`, `net-scene`, `server-bin` | Criteria 1(b) and 1(c) in short form on the M1 under load; row 99's span | 7 |
| `session-ci` | The nightly's `session` jobs, record on linux-x64 and replay on aarch64; `measure.yml`'s legs for `net-replay`'s count and the server's x86 figures. A workflow change, pushed alone | `journal`, `server-bin`, `swarm` | Criterion 2 across machines; rows 85, 141, 146, 289 as a runner's figures | 5 |
| `vk-loss` | D195's lane for a `VkDevice` lost under MoltenVK, with `reviewer-gpu`. Only if MoltenVK stays in the M1's gate | Milestone 3's exit, step 8 | Row 202 | 8 |

**Order.**

| Track | Lanes, in order | Runs |
|---|---|---|
| N | `net-facade`, `net-transport`, `net-wire`, `net-pack`, `net-client`, `net-input`, `server-net`, `server-bin`, `client-worlds`, `hold`, `client-bin`, `predict-budget` | 94 |
| S | `sour-arch`, `net-api-m4`, `session-design`, `journal`, `save-paths`, `server-regions`, `net-scene`, `haswell`, `predict-claims`, `swarm`, `session-ci` | 84 |
| S, conditional | `vk-loss` | 8 |

The floor is 178 runs, and 186 with `vk-loss`. Milestone 2 spent about 2.3 times its plan's
floor, which makes this plan expect about 410.

The longest chain is track N itself. Criterion 1's timing is read after `server-bin`, 63 runs
in, once `swarm` has merged on track S. Criterion 3 is read at the track's end. Track S reaches
`swarm` at its run 72, after track N's `server-bin`, so neither track waits long for the other.

**`net-facade` is one facade and not two.** The wire's bytes and the crate's surface are decided
together, because the packer's delta baseline, the ack field and the reliable channel are one
design. What would change it: the first review finding the facade too wide to read, which splits
the wire's byte forms into a facade of their own, six more runs.

**`session-design` is a facade of an assembly crate.** `docs/agents.md`, section 2, gives a
facade to a crate other crates are written against, and here seven lanes edit `lactose-app`
one at a time, each against signatures the others must read. Without it `server-net` and
`client-worlds` each design half of one surface. What would change it: the first review finding
that `net-facade` already fixes everything `lactose-app` gains, which folds the two.

**`predict-claims` stays in milestone 4, off every chain.** No criterion reads a claimed body. The
spike measured fifty thrown bodies at about 327 corrections a minute once the solver's history
departs (row 113), and rows 112 to 114 name predict's milestone 4 review. The lever is a solver
baseline sent with a full frame, which is a control message of `lactose-net-host`. Finding that
at milestone 5, under a game, would cost more than seventeen runs. What would change it: the
owner wanting the exit sooner, which re-gates the three rows to 5 and saves the seventeen.

**Rules that bind every lane.**

- One lane at a time edits `lactose-app`: in order `journal`, `save-paths`, `server-regions`,
  `server-net`, `client-worlds`, `hold`, `predict-budget`. `server-net` waits for
  `server-regions`' merge.
- `predict-claims`' lane edits `lactose-predict` and `lactose-net`. If its decision reaches
  `lactose-app`, it waits for the lane of track N that is there.
- One lane at a time edits `tools/xtask/src`. On track S that is the track's order. A lane of
  track N that adds a measurement, `client-worlds` for `net-replay` and `client-bin` for
  `net-solo`, says so in its brief, and the coordinator holds one of the two if both tracks
  would be in that directory.
- A system that writes hashed state is declared in a library and runs in a recorded test (D152).
  A new recording test joins `[harness]`'s list in the merge that brings it.
- `lactose-net` is outside the boundary, forbids `unsafe`, and is in `crate-tiers.toml` already.
  `lactose-app-server` joins `[feature_roots]` with its first commit.
- An amendment of `lactose-net-host` after `net-transport` freezes it is an addition, and is
  called out in the change that makes it.
- A lane that moves a recorded stream says which and why, and merges alone.

## 4. Machines, workloads and result files

| Machine | What it can show | What it cannot |
|---|---|---|
| The M1 | Every timing of this plan, in a quiet window: the server's four frame workers on the performance cores, the swarm on the efficiency cores. The aarch64 half of criterion 2 and of architecture mode, at every merge | A server on Linux or on x86-64. A client and a server on two machines. Thirty-two whole clients beside a server |
| CI's linux-x64 runner | The server binary on its own platform: that it runs the session, writes a journal and mounts a pack. The x86 recording of criterion 2. A count that is a function of seeds | A timing: the runner is shared, and its figures are recorded as a runner's and held to nothing |
| CI's windows-x64 runner | The UDP transport's conformance and every recorded test on Windows | A client that draws. A timing |
| CI's macos-arm64 runner | The nightly's comparison, when it is given a machine | Anything a plan can wait on, while its queue is short |
| A hosted linux-arm64 runner | The pull request's aarch64 leg and the nightly's replay of the journal | Not verified to be offered to this repository (section 8) |

The M1's quiet window runs once, on a measurement commit named as D165 names one. It holds every
lane that changes a measured input: all of track N, `server-regions`, `net-scene` and `swarm`.

| Measurement | Workload | Read against |
|---|---|---|
| `net-32` | The session: the server binary on `walkers`, the swarm's thirty-two bots, the link, ten minutes, each bot leaving and joining again at least three times. Records each tick and its spans (inputs and sessions, the step, the gather, the hand-off), each join's time, the packer's send intervals, each bot's lateness, both processes' CPU time | Criterion 1(b): P99 of the tick under 16 ms, of the tick less its step under 9 ms. Criterion 1(c): the longest join under 2 s. Recorded: the maximum, each tick over 16 ms with its spans, the same session with no client |
| `net-solo` | The server binary and one whole client on the null device, the link in the client's transport, the traversal for ten minutes, three runs. Ten joins of the whole client | Criterion 3: fewer than ten corrections in each run. Criterion 1(c): the longest join under 2 s |
| `net-replay` | In one process over the loopback pair under the link: `spike-net`'s eight replays re-based on `lactose-net`, and the traversal on the server's clock and under the clock script | Criterion 3's bound for the traversal. The baseline `docs/results/spike-net-apple-m1-2026-11-16.md` at `8941997` for the eight |
| `server-regions` | The headless binary with thirty-two scripted anchors walking `field-500k` apart and together, ten minutes, no network | Decision 5.10's figure; the server's two budget numbers |

A run of `net-32` or `net-solo` is no reading when the machine was loaded, when a bot sent more
than one in a hundred of its packets over a tick late, or when the swarm's process used more
than three of the four efficiency cores. The file says which.

## 5. Decisions this plan takes

### 5.1 Thirty-two clients on one M1

A simulated client is `lactose-net`'s client end with no world. It performs the handshake, sends
a scripted player's input sixty times a second with its redundant history, decodes every
datagram, acknowledges, keeps the receiver's books, answers a readiness request after a seeded
delay, and leaves and joins by its script. That is everything a server can observe of a client,
so the server's cost for a bot is its cost for a client. A bot steps no world, predicts nothing
and draws nothing.

Thirty-two bots run in one process of their own, `lactose-swarm`, whose threads are of the
background class (`WorkerClass::Background`), which the M1 runs on its efficiency cores
(architecture section 22, on milestone 0's loads). The server binary runs in release in the
first process, its frame workers on the four performance cores. The link is injected in the
swarm's transport, in both directions, so the server's transport is the one that ships and
nothing needs the operating system's packet filter.

Thirty-two whole clients cannot run on the M1 beside a server whose tick is measured. Each
steps two worlds on frame workers, and the M1 has four performance cores, which the server's
frame workers hold. The tick would then be read under thirty-two clients' load on its own
cores, which is a reading section 20 rules out, and not under their traffic. So the criterion
is split. What a
client's state converges to is shown in ticks by `session`, in one process, with a replicated
world for each of thirty-two client ends, on three platforms. What the server's tick costs is
shown in time by `net-32`, with bots. What a whole client's join costs is shown in `net-solo`,
alone.

The server's own background work, its packer among it, shares the four efficiency cores with
the swarm. The file records the packer's send intervals and the swarm's CPU time, and section 4
says when a run is no reading. If the swarm cannot hold its pace there, the M1 cannot read
criterion 1(b) at thirty-two. The verdict is then "not read", the figure at sixteen bots is
recorded, and the criterion is carried with its x86 half. A smaller swarm is not passed as the
criterion.

What would change it: a second machine at hand, which takes the swarm off the M1 and lets whole
clients join; a bot that the first review shows the server can tell from a client.

### 5.2 Criterion 1: the session, the tick and convergence

**The session is `walkers`.** It is the one cooked world the tree streams, steps on a server
under SOUR and holds collision for: sixteen regions of cooked terrain and `game-sim`'s 256
walkers. Each player that joins gets a character (`net-scene`). The routes pass every player
through the walkers' region, so a relevance set reaches 287 other entities, and they cross
every border. The link is criterion 3's: a round trip of 100 ms, one datagram in a hundred
lost, jitter under a tick, reordering within a frame, as the spike's link has them.

**The tick is read at its 99th percentile, as D156 reads tick start.** It is the wall time from
a tick's start to the end of the last pass that must finish before the next begins: the input
sync point, the step and the gather. Packing is off the critical path (section 9) and is read by
its send intervals. The maximum, and each tick over 16 ms with its spans, are recorded.

**The tick less its step is held to 9 ms.** The session's step is light, and section 9.1 bounds
a server's cost by its active entities, so 16 ms over this world alone would show little. What
milestone 4 adds to a tick is the network's part. Held to 9 ms, it leaves a step the 7 ms of
milestone 1's two budgets, 4 ms for the tick and 3 ms for the physics phase. The gather grows
with the rows that changed and its figure at 100,000 rows is row 99's. A server's capacity at
the game's weight is milestone 5's to read, and a new row carries it.

**Converged** means the client has applied a frame over a whole baseline of its relevance set.
In `session` that is judged by state: the hash of the client's replicated rows equals the
server's rows of its relevance set for the same tick, within 120 ticks of the tick that applied
the join. In `net-32` it is judged by the receiver's books and timed on the bot's clock from its
first datagram, so the handshake and its cookie are inside the 2 s. A leave is half by message
and half by silence.

What would change it: a network's part between 6 and 9 ms, which goes to the owner with its
spans before the exit and not at it; a join over one second, which is reported the same way.

### 5.3 Criterion 2: the recording

A recorded server session is the server binary's journal (section 15.5): the inputs of every
tick as the sync point applied them, with the world hash of every tick beside it. It is replayed
from its start, which needs no checkpoint. The replay from a checkpoint taken with contacts live
is `journal`'s recorded test, in process (row 116).

**A hosted runner's recording is an x86 recording.** The journal is a record of inputs and
hashes. What the criterion asks of the recording machine is that x86-64 code computed those
hashes, at the baseline `.cargo/config.toml` pins, and a hosted linux-x64 runner does that. It
is also the only place the server runs on its own platform. Which x86 features the host has is
the Haswell-masked run's question, not this one's.

**It is replayed on two aarch64 machines.** A hosted aarch64 runner replays the nightly's
journal in the same run. The M1 replays that run's artifact at the exit, and after any merge
that changes a boundary crate while no hosted aarch64 runner has replayed one. A journal replays
on the build that wrote it (`crates/sim/README.md`), so the replay refuses a journal whose
boundary build ID is not its own, which holds the ID equal across platforms.

What would change it: a hash that differs, which is a finding and calls for the two machines'
logs, as section 22 says of the spike.

### 5.4 Criterion 3: the character and the count

**The character is in the walk's form:** a kinematic capsule placed by a ray on the cooked
collision, moved by its player's input (D190). D190 names milestone 4 predicting walkers as
what would change its choice; this plan keeps it, because the form is a function of input and
height with no solver history. A dynamic capsule on the same route is recorded in `net-replay`
and held to nothing. The spike's baseline is 0 corrections a minute for the kinematic character
and 0.1 for the dynamic capsule on the server's clock, and 0.9 and 1.0 under the clock script.

**A correction is a reconciliation that re-simulates,** whatever caused it: a mismatch, a
substituted input or a repair. The count starts at convergence. The clock script stalls the
client once, for thirty frames, and the criterion's link has no stall. So under the script the
stall and the sixty frames after it are counted apart, the window the spike's own assertions
set apart (`crates/app/tests/spike.rs`, `STALL`). Nine of the baseline's corrections under the
script fall in the stall's cycle, for either character.

**Static geometry is `walkers`' cooked terrain,** bound into the prediction world's solver by
reference (D174). The route crosses at least eight borders, so regions load and unload on the
client and the hold is on the path.

**The criterion is read twice.** `net-solo` reads it with real clocks, two processes and the UDP
transport. `net-replay` reads it in one process, where the count is a function of the seeds and
is the same number on every platform, which is how its x86 half is read without an x86 machine.

What would change it: the owner wanting characters that rest by contact, which makes the dynamic
capsule the criterion's; a count outside the stall at or over ten, which the exit reports as it
finds it.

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
budget (section 20: a number taken while other work loads the machine proves nothing). Question
3 of section 9 puts the alternatives to the owner.

Rows 129 and 141, which the owner sent to milestone 4 on 23 December 2026, are read at a PC's
first session if one is at hand before the exit. Otherwise their Windows halves are not read
and are carried to milestone 5 with what D197 carries. Row 141's Linux half is the runner's.

A gate on a hosted macOS runner holds nothing while that queue is short. No lane of this plan
and no step of its exit waits on one: the M1 is the aarch64 machine of record, and the nightly's
macos-arm64 comparison is read when it runs.

### 5.6 Architecture mode on every pull request

A pull request's `sour` job becomes one job for each of three legs, linux-x64, windows-x64 and a
hosted linux-arm64 runner. Each runs the pull-request modes and emits its baseline hashes, and
`sour (architecture)` compares them. The nightly keeps every mode on the three platforms of
section 20 and adds the linux-arm64 leg.

The M1 holds the comparison whether or not a hosted aarch64 leg ran. The merge gate already
runs `cargo xtask sour run --pr` on the M1 (`docs/agents.md`, section 4). It now emits its
hashes, and after the push the coordinator compares them with the linux-x64 file of that
push's run. So every merge has an x86 against aarch64 comparison within the hour.

If the Windows leg passes 10 of its 15 minutes, it runs the baseline alone. If `session` at
thirty-two clients takes the job past that mark on any leg, the pull request runs it at eight
and the nightly at thirty-two.

The float `%` lint (row 90) lands in the same lane, as D149 placed it. The
Haswell-masked run is nightly and not a pull request's: it runs under an emulator, over the
baseline of the recording tests alone, and its cost is not known (row 147).

What would change it: no hosted linux-arm64 runner offered to the repository, which leaves the
pull request with two x86 legs and the M1's comparison, and sends the nightly's replay of
criterion 2 to the macos-arm64 runner and the M1.

### 5.7 The transport is the engine's own, over UDP

`lactose-net` implements `Transport` over the standard library's UDP socket, on the network
thread. `lactose-net-host` already holds the model this needs: datagrams of at most 1,200
bytes, a packet sequence, an ack field, a ring from packets to entities. The reliable ordered
channel, fragmentation and delivery acks are `net-wire`'s. It brings no dependency and no
`unsafe`, and `lactose-net` stays out of section 21's table.

It rules out a QUIC library. The ones this planner knows either run on an async runtime, which
section 2 rules out, or are a state machine the caller drives, and each brings a TLS stack whose
build needs a C toolchain for every target the merge gate lints. A stream transport would also
put its own congestion control and its own acknowledgements under a packer that budgets bytes
and codes deltas against what was acknowledged. It rules out a C or C++ library behind FFI,
which would add `lactose-net` to section 21.

What would change it: the owner choosing encryption now (question 2), which makes an outside
library the cheaper way to an encrypted session and reopens this choice.

### 5.8 What a server is exposed to, and who a player is

The architecture says nothing of it. Milestone 4's server is for players its host trusts, on a
LAN or behind a port the host forwards. It still listens on an open port, so it owes what keeps
a stranger's packets from hurting it:

- no state for an address before that address returns a cookie the server checks without state;
- no reply larger than the datagram it answers, so the server amplifies nothing;
- a cap on connections in all and for one address, which is also section 9.7's join cap;
- every parser bounded by its datagram, with a corpus of malformed datagrams replayed in CI;
- inputs validated as `lactose-input` already validates every received image.

A join names a player key, 128 bits the client keeps in its profile and sends in clear after the
cookie. Knowing the key is being the player: the server maps it to the player's rows in its
save, so a reconnect and a return another day are the same player. `PlayerId` stays the
session's.

Not owed at milestone 4: encryption, a password, accounts, bans, and any defence against a
client that cheats beyond the server's authority over the simulation. A new row holds them open,
decided before a build leaves the owner's machines.

What would change it: the owner's answer to question 2.

### 5.9 The journal and the hold

The journal's bytes, writer, reader and replay driver are `session-design`'s to shape and
`journal`'s to build. The writer appends a tick's frame off the tick, through `lactose-io`.
`cargo xtask session replay <file>` runs the driver and compares every tick's hash.

Readiness enters the server tick as `SessionEvent::Ready { region }`, journaled like a join
(section 14, row 104). A `TickInput` field is ruled out: readiness is a player's event at a
tick, which is what a session event is. A journal with no `Ready` replays as before, so no
recorded stream moves until a test uses it.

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

What would change it: `region-cycle`'s file of milestone 3's record showing an unload that
costs under a millisecond for its 100,000 rows, which makes the bound unlikely and lets the lane
be briefed at seven runs.

### 5.11 What is cut, and what is re-gated

- **The overload ladder's climb, and `decimate`, go to milestone 5.** No criterion reads the
  ladder, and the criterion's tick is read with the ladder idle. Its second rung decimates
  non-player systems, which the game brings. Milestone 4 builds the two deployment parameters
  section 9.7 names, the activation radius and the join cap. What would change it: a tick's P99
  over 12 ms in `net-32`, which brings the ladder back before the exit.
- **Player profile portability goes to milestone 5.** A player's state is its rows in one
  server's save (section 2, "Server-owned"). Carrying them to another host needs a proof of who
  the player is, which decision 5.8 does not build.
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

### 5.12 What waits on milestone 3's exit

| What | Where | On one side | On the other |
|---|---|---|---|
| Whether MoltenVK stays in the M1's gate | The exit's step 8 | It stays: `vk-loss` runs, eight runs, last on track S | It leaves: row 202 is re-gated to 5 and no lane is built |
| A region's unload | `region-cycle`'s file of the record | Under a millisecond for its 100,000 rows: decision 5.10's bound is unlikely, and `server-regions` is briefed at seven runs | Otherwise it is briefed at nine, with the bound in its scope |
| A criterion ruled "not met" with another lane | The exit's step 7 | That lane runs first, on the track its crate is on | Nothing |

No other decision of this plan reads the record. Its four files are of the GPU scene, the
picture, a region's cycle and memory, and this milestone's server draws nothing.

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
packer in the tree. `sour-arch` is first on its track because every later lane merges under it.

## 6. Text for the coordinator (exact)

Every OLD below occurs exactly once in its file at `a8bf5bc4`. Revision 3.6's entry is D198 and
the plan's is D199. Only section 6 cites either number. If another decision is applied first,
each moves up by one. All of it is documents. It is applied at the owner's approval of this
plan, in one step, with the owner's three answers, and after milestone 3's exit has closed.
Where an answer other than the recommended one changes a text, the change is given beside it.

### Architecture revision 3.6

Nine replacements in `docs/architecture.md` and one line of `CLAUDE.md`. `CLAUDE.md` is the
owner's file: its line is proposed here and applied only on the owner's approval. The marker is
one unit: the status, section 8.1's "At revision 3.5" and `CLAUDE.md`'s marker line are applied
together or not at all.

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
architecture mode over those modes' baseline: linux-x64 against windows-x64 and against an
aarch64 leg, a hosted linux-arm64 runner where one is offered (D199). The nightly compares
macos-arm64 as well. The development Mac's run at every merge is compared with that push's
linux-x64 file, so every merge has an aarch64 comparison whether or not a hosted aarch64
runner was given a machine. The Haswell-masked run gates milestone 4 and runs nightly, wired
under an emulator that hides every CPU feature newer than the x86-64-v3 baseline. Until then
~~~

**Section 9.1.** OLD:

~~~
Section 9.7 gives the capacity model.
~~~

NEW:

~~~
Section 9.7 gives the capacity model.

The transport is the engine's own, over UDP datagrams of at most 1,200 bytes, with a reliable
ordered channel beside the unreliable one (D199). A server keeps no state for an address before
that address has returned a cookie the server checks without state, answers no datagram with a
larger one, caps the connections it holds in all and for one address, and bounds every parser
by its datagram. That is what a server owes at milestone 4, whose players are people its host
trusts. A join names a player key the client keeps, and knowing the key is being the player.
Nothing is encrypted and no account exists. What a server that strangers may join owes is a
row of `docs/verification.md`, decided before a build leaves the owner's machines.
~~~

If question 1 is answered with an outside library, the first sentence names it and the lanes
`net-transport` and `net-wire` are planned again. If question 2 is answered with encryption,
"Nothing is encrypted" becomes "A session is encrypted under the server's password", and the
plan gains a lane.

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
sixteen regions of cooked terrain and its 256 walkers, with a character for each player that
joins, a kinematic capsule its input moves over the terrain's collision. Its link gives a round
trip of 100 ms, loses one datagram in a hundred, jitters by less than a tick and reorders within
a frame. A simulated client is `net`'s client end with no world: it performs the handshake,
sends a scripted player's inputs, decodes and acknowledges what it is sent, and is all a server
can observe of a client. Thirty-two of them run in a second process on the background class,
beside the server binary, on an Apple M1. The server tick is the wall time from a tick's start
to the end of its last pass, read at the 99th percentile of a ten-minute session and held to
16 ms; the tick less its step is held to 9 ms, which leaves a step the 7 ms of milestone 1's two
budgets. A joining client is converged when it has applied a frame over a whole baseline of its
relevance set: within 2 s on its own clock in that run, and within 120 ticks, by the hash of
its replicated rows against the server's, in a recorded session of thirty-two client ends in one
process. A recorded server session is the server binary's journal, written on a hosted
linux-x64 runner, which is an x86-64 host at the pinned baseline, and replayed from its start on
aarch64, on a hosted runner and on the M1, with the world hash equal at every tick. Solo
traversal is one whole client, both worlds, walking the terrain across region borders for ten
minutes. A correction is a reconciliation that re-simulates, counted from convergence: fewer
than ten, in two processes on the M1, and in a replay in one process whose count is a function
of its seeds and the same on every platform.

No x86 machine is at hand for milestone 4 (D197, D199). The server tick and a join on an x86-64
machine are not read in it and are carried to milestone 5, and neither is called met. A hosted
runner's figures are recorded as a runner's and held to no budget.
~~~

If question 3 is answered with a rented machine, the last paragraph becomes: "The server tick on
x86-64 is read in one sitting on a rented Linux host, named in its file (D199)." If it is
answered with a hold, the paragraph is dropped and the exit waits. In either case the next
replacement is not applied.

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
**D198. Architecture revision 3.6: how milestone 4's criteria are read, the transport, what a server is exposed to, and architecture mode's legs on a pull request** (§8.1, §8.3, §9.1, §20, §22, §22.1, `CLAUDE.md`, `docs/plans/milestone-4.md`)
- Why: at `a8bf5bc4` section 22 gave milestone 4 three proofs and named no world, no link, no
  statistic for the tick, no meaning for "converged" or "a correction", and no machine. Section
  9 named no transport and said nothing of what a server is exposed to. Section 8.3 moved
  architecture mode to every pull request without saying which platforms a pull request
  compares, while the hosted macOS runners went without machines. Milestone 4's lanes read those
  sentences. This entry writes in D199 where it touches them.
  - *The marker moves with the status and section 8.1's sentence, as one unit.*
  - *Section 8.3 names a hosted linux-arm64 runner "where one is offered".* Whether one is
    offered to the repository is not verified, and the development Mac's comparison holds
    without it. Rules out an architecture that states a platform before its first run.
- Driven by: `docs/plans/milestone-4.md`, section 6; D153, D197.
- Replaced: section 8.3's "architecture mode moves to every PR from milestone 4", by the legs;
  section 20's "architecture mode run nightly"; section 22.1's player profile portability at
  milestone 4.
```

### Decision entry: the plan's rulings

```
**D199. The milestone 4 plan: how its criteria are read, what a simulated client is, which machine proves each, the transport, what a server owes a stranger's packets, the order the network is built in, and what is re-gated** (§5.1, §8.3, §9, §14, §15.5, §19, §20, §22, §22.1, `docs/plans/milestone-4.md`)
- Why: section 22 gives milestone 4 three proofs. The Apple M1 is the only machine at hand. At
  `a8bf5bc4` `lactose-net` and the server binary do not exist, the packer and the receiver are
  models in tests, `Client` is the prediction world alone and the journal has no bytes.
  - *A simulated client is `net`'s client end with no world, and thirty-two run in a second
    process on the background class.* It is all a server can observe of a client. Thirty-two
    whole clients do not fit on an M1 beside a server whose tick is measured. What a client's
    state converges to is shown in ticks, by a recorded session of thirty-two client ends with
    replicated worlds in one process. Rules out a smaller swarm passed as the criterion: if the
    M1 cannot pace thirty-two, the tick is not read.
  - *The session is `walkers`, and the tick less its step is held to 9 ms.* The tick is read at
    its 99th percentile, as D156 reads tick start. The session's step is light, so 16 ms over
    it would show little; 9 ms leaves a step the 7 ms of milestone 1's two budgets. A server's
    capacity at the game's weight is milestone 5's. Rules out a ballast world built for the
    criterion.
  - *A hosted linux-x64 runner's journal is the x86 recording.* The criterion asks that x86-64
    code computed the hashes, at the pinned baseline. It is replayed on a hosted aarch64 runner
    and on the M1. Rules out waiting for an x86 machine to record on.
  - *A correction is a reconciliation that re-simulates, counted from convergence, and the
    character is a kinematic capsule in the walk's form (D190).* The criterion is read in two
    processes on the M1 and in a replay whose count is a function of its seeds.
  - *Milestone 4 exits on the M1's files and on CI.* The server tick and a join on x86-64 are
    not read and are carried to milestone 5; neither is called met. No step waits on a hosted
    macOS runner.
  - *A pull request compares linux-x64, windows-x64 and an aarch64 leg, and the M1's merge run
    is compared with each push's linux-x64 file.* The Haswell-masked run is nightly.
  - *The transport is the engine's own, over UDP.* Rules out a QUIC library and a C library
    behind FFI. The owner's answer of <date>.
  - *A server is for players its host trusts.* It keeps no state before a cookie returns,
    amplifies nothing, caps its connections and bounds every parser. A join names a player key
    sent in clear. Rules out encryption, a password and accounts at milestone 4. The owner's
    answer of <date>.
  - *Readiness is `SessionEvent::Ready`.* Rules out a `TickInput` field.
  - *The re-simulation budget is half of what a whole client's frame leaves of 16.67 ms at its
    99th percentile, 5 ms at most, and the ring's depth is that over the running median of a
    re-simulated tick, sixty at most.* A depth under twenty goes to a planner's decision.
  - *A tick lets go of at most one region if the step that lets six go costs a server over
    4 ms* on the quiet M1; otherwise no bound is built.
  - *Re-gated to milestone 5:* the overload ladder's climb and `decimate`; player profile
    portability; the gather split from extract; lag compensation's history; region resources
    corrected in the prediction world.
- Rules out: a facade for a crate no lane of milestone 4 writes against; a criterion called met
  on a hosted runner's timing.
- What would change it: a second machine at hand; a network's part of the tick over 6 ms; a
  tick's P99 over 12 ms, which brings the ladder back; no hosted linux-arm64 runner.
- Driven by: architecture section 22; D139, D143, D151, D153, D156, D174, D190, D194, D197; the
  rows of `docs/plans/milestone-4.md`, section 2; the owner's three answers of <date>.
- Replaced: nothing of the architecture beyond D198's amendments.
```

### Verification rows

New rows are appended to the table that holds row 321. Every other row of section 2 changes
when its lane merges.

~~~
--- new row ---
| Milestone 4's server tick on x86-64 (D199): section 22 holds the tick of a server with thirty-two clients to 16 ms. It is read on the Apple M1 alone, in result file `net-32`. The server ships for Linux on x86-64 and no such machine is at hand. Not read, and carried: the tick and a join's time on an x86-64 machine, and a client and a server on two machines. A hosted runner's figure is recorded as a runner's and proves no timing | 5 |

--- new row ---
| A simulated client is `net`'s client end with no world (D199). Open: whether a server can tell one from a client, by its acknowledgements or its pace; and a server's tick beside thirty-two whole clients, which no machine at hand can run | 5 (before a game is played by more than its testers) |

--- new row ---
| A server's capacity at the game's weight (D199): milestone 4 holds the tick less its step to 9 ms on `walkers`, whose step is light. Open: the tick of a server that steps the game's world with thirty-two clients, the gather's share of it as changed rows grow (the row "`lactose-net-api` is implemented"), and whether `columns_erased` needs an iterator that allocates nothing | 5 |

--- new row ---
| What a server that strangers may join owes (D199): milestone 4's server keeps no state before a cookie returns, amplifies nothing, caps its connections and bounds its parsers. Its traffic and its player keys travel in clear, and a player is who their client says. Open: encryption, a password, accounts, bans, a client that cheats within its inputs | 5 (before a build leaves the owner's machines) |

--- new row ---
| A hosted linux-arm64 runner as the pull request's aarch64 leg (D199): not verified to be offered to the repository. The first run of `sour-arch`'s job is the check, with the pinned toolchain, nextest and the vendored Rapier. Without it the development Mac's comparison holds every merge | 4 |

--- new row ---
| The overload ladder's climb (D199): section 9.7's ladder is not built at milestone 4, whose criterion is read with it idle. The activation radius and the join cap are deployment parameters of the server binary. Open: the climb by a tick over budget, which must enter the tick as a journaled input, and `decimate` | 5 |

--- new row ---
| Lag compensation's history and the input sample's schema version 2 (section 9.5; D199): `LagCompensationHistory` is a named place with no shape | 5 (with the first system that asks for a past pose) |

--- the row "Player portability between hosts": replace its gate cell ---
5. Re-gated from 4 (D199): a player's state is its rows in one server's save, and carrying them needs a proof of who the player is, which milestone 4 does not build

--- the row "Two section 5.2 and 9.7 features are not in the ECS facade": replace its gate cell ---
5 (decimation, with the overload ladder's climb, re-gated from 4 by D199; `ordered` and per-region reductions, first needed by game systems)

--- the row "Region resources mutated after relevance": replace its gate cell ---
5. Re-gated from 4 (D199), on the row's own condition: before a game predicts an owner's despawn or region move

--- the row "A frame that waits, for a region": replace its gate cell ---
5. Re-gated from 4 (D199): milestone 4 builds no shown server with clients, and the server binary shows nothing
~~~

### Other text

`crates/app/README.md`, `crates/net-host/README.md`, `crates/net-api/README.md`,
`crates/predict/README.md` and `crates/sim/README.md` each list under "Not in this crate yet"
what this plan gives a lane. Each sentence changes in that lane's merge and not here.
`crates/presentation/README.md` and `crates/anim/README.md` name the interpolation of a remote
phase as `lactose-net-host`'s for milestone 4: `net-facade` shapes it and `client-bin` shows it.

## 7. The exit

Milestone 4 exits when these have happened, in this order.

1. A measurement commit exists, named as D165 names one, and holds every lane of track N,
   `server-regions`, `net-scene` and `swarm`. The M1's quiet window has run on it, and `net-32`,
   `net-solo`, `net-replay` and `server-regions` are on main for the M1.
2. Every queue of section 3 has drained, so section 22's delivers are on main, and the spike's
   own packer, input task, estimator and link are gone from the tree.
3. A push at or after the measurement commit has a green `sour (architecture)` over the legs
   that were given a machine, linux-x64 and windows-x64 among them, and the M1's comparison
   with that push's linux-x64 file is equal. A nightly at or after it has recorded the session
   on linux-x64, and its Haswell-masked run is equal or its finding is in the row. A hosted
   aarch64 or macOS leg that was given no machine holds nothing here; the row says which legs
   ran. The run ids are in the rows.
4. The M1 has replayed that nightly's journal with every hash equal. If no hosted aarch64
   runner replayed it, the M1's replay is the criterion's and the row says so.
5. The UDP transport has passed `lactose-net-host`'s suite on three platforms, and the lane's
   entry records the freeze.
6. The coordinator's pass has left every row of `docs/verification.md` whose gate names
   milestone 4 Done or re-gated.
7. A `reviewer` and a `reviewer-concurrency` read each criterion of section 1 against its test
   and its file. They report one verdict for each: met; met as restated, naming the decision;
   not read and carried to milestone 5; or not met. The x86 halves of criteria 1(b) and 1(c)
   get the third and no other. They check that no run was a reading section 4 rules out, and
   they re-run what they can on the M1.
8. The owner rules on every "not met": another lane, or a restatement recorded in the decisions
   log. A criterion not read is no miss and is not ruled on here.
9. The owner is asked whether a project review reads the seams at that commit.
10. The planner writes the milestone 5 plan.

## 8. What this plan could not verify

- This plan ran nothing and built nothing. Every figure in it is a row's, a result file's or a
  decision entry's.
- That thirty-two bots and the server's background work fit on the M1's four efficiency cores.
  No figure exists for a bot, for the packer or for the session's step. Milestone 0's evidence
  that the background class stays off the frame workers is about two zstd loads.
- That a hosted linux-arm64 runner is offered to this repository, and that the pinned toolchain,
  nextest and the vendored Rapier build there. It is this planner's knowledge of the host's
  offer, not a run.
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
  no run shows the count that leaves, and none shows the traversal on cooked collision at all.
- The client's frame time, which decision 5.13 reads in `net-solo`. This plan found no file of
  milestone 3's record that holds it.
- That `walkers` holds thirty-two input-driven characters. `game-sim` has no player's character,
  and `net-scene` builds the first.
- That a server steps `field-500k` for `server-regions`' measure. The plan read that scene's
  parameters and not who moves its rows.
- The statement about QUIC libraries in decision 5.7 is from this planner's knowledge, not from
  a build of any of them.
- The shortage of hosted macOS runners is the coordinator's record of recent pushes, in no file.
- Of the decisions log, D194's addendum and D195 to D197 were read whole. The other entries
  cited were read at the lines that name milestone 4.
- The sizes of section 3 are floors by the plan's rule. `net-facade` is the widest facade the
  project has asked for, and `net-pack` the lane most likely to pass ten.

## 9. Questions for the owner

Each stands alone. The first option of each is the plan's recommendation.

```json
{
  "questions": [
    {
      "header": "Transport",
      "question": "Milestone 4 builds the network, and nothing in the engine opens a socket yet. The design so far already defines the packets (1,200-byte datagrams, sequence numbers, acknowledgements), but not what carries them. Should the engine write its own transport over plain UDP, or build on an outside networking library?",
      "multiSelect": false,
      "options": [
        {
          "label": "Our own, over UDP (Recommended)",
          "description": "The engine sends its own datagrams through the standard library and writes its own reliable channel. About 15 agent runs, already in the plan. No new dependency and no unsafe code, and the packet design already written is used as it is. The cost: reliability, and any encryption added later, are ours to write and review."
        },
        {
          "label": "An outside QUIC library",
          "description": "A library supplies reliable streams and encryption. The ones the planner knows need either an async runtime the architecture rules out or a hand-driven state machine, and bring a TLS stack that needs a C toolchain in every build. The packet design would be redone around the library: about 10 more runs, an architecture amendment, and the first large outside dependency in the simulation's path to the wire."
        }
      ]
    },
    {
      "header": "Exposure",
      "question": "A game server listens on an open port, and the architecture does not say who it must be safe against. What should a milestone 4 server defend against, and how does it know who a player is?",
      "multiSelect": false,
      "options": [
        {
          "label": "Trusted players only (Recommended)",
          "description": "The server is for people its host trusts (a LAN or a forwarded port). It still resists strangers' packets: no memory spent on an address until it answers a challenge, no reply bigger than the request, connection limits, and every packet validated. A player is identified by a key their client keeps, sent unencrypted. About 4 runs inside lanes already planned. Not built: encryption, passwords, accounts, bans. A verification row keeps those open before any build leaves your machines."
        },
        {
          "label": "Encrypted, with a password",
          "description": "Adds an encrypted session and a server password, using an outside cryptography library (the first in the tree). Someone on the network path can no longer read traffic or steal a player's key. About 12 more runs and a dependency review. Still no accounts, and it reopens the transport question, since a library that encrypts may as well carry the packets."
        },
        {
          "label": "Accounts and public servers",
          "description": "Players prove who they are to any server, which also lets a character move between hosts. This needs an identity service and a design proposal before any lane; it is not sized, and it moves milestone 4's exit by at least that proposal."
        }
      ]
    },
    {
      "header": "x86 tick",
      "question": "Milestone 4 must show a server with 32 clients ticking in under 16 ms. The only machine on hand is the Apple M1. The server ships for Linux on x86-64, no such machine has been available, and no PC is available at all with no date known. Hosted CI machines can run the server but are shared, so their timings prove nothing. How should the x86 half be handled?",
      "multiSelect": false,
      "options": [
        {
          "label": "M1 now, x86 carried (Recommended)",
          "description": "Close milestone 4 on the M1's measurement. Record the x86 reading as 'not read, and carried to milestone 5', never as met, as milestone 3 did for its Windows GPU figures. CI still proves the server runs correctly on Linux x86-64 and that a session recorded there replays identically on ARM. No cost now; the risk is a timing miss on x86 found a milestone later."
        },
        {
          "label": "Rent a Linux machine",
          "description": "Take one measurement sitting on a rented dedicated x86-64 Linux host, the server's real platform. Costs the rental and about 3 agent runs to brief and read it. It puts the repository's code on a machine outside your hands (the repository is public and the run needs no secrets), and a rented host's noise may still blur the figure."
        },
        {
          "label": "Hold for a PC",
          "description": "Keep milestone 4 open until a PC is available to read the tick. No date is known, and a PC here runs Windows, not the server's Linux."
        }
      ]
    }
  ]
}
```
