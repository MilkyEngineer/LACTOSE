//! A model of what a client does with one region's content, between the push of a
//! document and both worlds' folds (`README.md`, "The session", *A region's content*;
//! D201).
//!
//! Plain values and nothing else: no store, no world, no executor, and no body of the
//! facade is reached. The client's part, [`Client`], is written from the README's table
//! and from nothing else: each of its functions is one row. Around it stand a server
//! that opens, widens, closes and re-opens regions and cuts full frames, a store whose
//! loads end in any order and may fail, tasks that take and release holds some rounds
//! after they are spawned, and two worlds that fold at their own ticks. [`Run::check`]
//! holds what the table promises after every push and every frame, and
//! [`Session::settle`] the rest once a script is quiet.
//!
//! A world's sync point is here as far as one thing goes: it unloads before it loads,
//! loads in ascending region order, and refuses a document that places an entity the
//! world holds in another region ([`Client::sync_point`]). An entity is a key a document
//! places, and a world holds it for as long as it holds the region from that document.
//! The stream that moves an entity or takes it out is not here, so the model refuses
//! more often than a client does: wherever a document places a key the world still holds
//! from an earlier one, which a client's stream has often moved by then. The pacer is
//! here as one number, the steps it gives the prediction world in a client frame.
//!
//! Each rule a review of D201 asked for, or this model found, is a field of [`Rules`]
//! that a test unsets: with it the run holds, without it the run is red. Each sequence
//! of those reviews is a script below, and the seeded runs sweep [`SEEDS`], a fixed
//! count.
//!
//! Lane `client-worlds` ports this file over the real client: the scripts and the checks
//! stand, and [`Client`] is replaced by `lactose_app::Client` over a store, an executor
//! and two worlds. The port is a unit test under `src/`, which reads a region's standing
//! and tries. Where the model lists several requests of one frame, the client gives the
//! one *The request* names.

#![forbid(unsafe_code)]
#![allow(dead_code, missing_docs)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Range;

type Region = u8;
type Asset = u16;
type Entity = u8;
type TryId = usize;
type HoldId = usize;

/// An exact-version table: the versions it names.
type Table = BTreeSet<Asset>;

/// The prediction world: it is ahead of the server, so every frame is due when it comes,
/// but a frame behind a full frame, which waits until that one is popped.
const PREDICTION: usize = 0;
/// The replicated world: one step a server tick, in order, behind after a hold.
const REPLICATED: usize = 1;

/// The model's `HOLD_LIMIT`, in client frames.
const HOLD_LIMIT: u32 = 10;
/// The model's `CATCH_UP_CAP`: the replicated world's steps a client frame.
const CATCH_UP: usize = 4;
/// The model's `CUT_RETRY_TICKS`: how long a region a full frame left out stays out.
const CUT_RETRY: u32 = 6;
/// The ticks between two full frames a client asked for.
const ASK_SPACING: u32 = 20;

// ---- What a server sends ----

/// A region's document, as a `Relevant` carries it.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Document {
    /// The tick it was cut at: with its region, the document's name.
    stamp: u32,
    baseline: Asset,
    /// The table the document carries, if the server had one when it cut it.
    table: Option<Table>,
    /// The server's mode of the region at the stamp.
    simulated: bool,
    /// Whether a bundle can be built from it (`RegionRelevance::to_bundle`).
    sound: bool,
    /// The entities it places: those that resided in the region at the stamp.
    entities: BTreeSet<Entity>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Change {
    Relevant(Document),
    Irrelevant,
    Assets(Table),
    Mode(bool),
}

/// One server tick's frame, as far as a region's content goes: one change a region.
#[derive(Clone, Debug)]
struct Frame {
    tick: u32,
    full: bool,
    regions: BTreeMap<Region, Change>,
}

impl Frame {
    fn delta(tick: u32) -> Self {
        Self { tick, full: false, regions: BTreeMap::new() }
    }

    fn full(tick: u32) -> Self {
        Self { tick, full: true, regions: BTreeMap::new() }
    }

    fn with(mut self, region: Region, change: Change) -> Self {
        self.regions.insert(region, change);
        self
    }
}

fn table(assets: &[Asset]) -> Table {
    assets.iter().copied().collect()
}

fn relevant(stamp: u32, baseline: Asset, assets: Option<&[Asset]>) -> Change {
    Change::Relevant(Document {
        stamp,
        baseline,
        table: assets.map(table),
        simulated: true,
        sound: true,
        entities: BTreeSet::new(),
    })
}

/// The same `Relevant`, its document placing `entity` too.
fn placing(mut change: Change, entity: Entity) -> Change {
    if let Change::Relevant(document) = &mut change {
        document.entities.insert(entity);
    }
    change
}

/// The same `Relevant`, of a document no bundle can be built from.
fn unsound(mut change: Change) -> Change {
    if let Change::Relevant(document) = &mut change {
        document.sound = false;
    }
    change
}

// ---- The store ----

/// What becomes of an asset's loads: each takes `delay` steps of the store, and the
/// first `failures` of them fail (`u32::MAX`: every one).
#[derive(Clone, Copy, Debug)]
struct Fate {
    delay: u32,
    failures: u32,
}

#[derive(Default, Debug)]
struct Slot {
    holders: u32,
    resident: bool,
    loading: Option<u32>,
    /// The loads that ended, well or not.
    loads: u32,
    /// A load failed and none has ended well since: what a read without a hold answers.
    failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Answer {
    Pending,
    Ready,
    Failed,
}

#[derive(Debug)]
struct Held {
    assets: BTreeSet<Asset>,
    answer: Answer,
    live: bool,
}

/// A store as `crates/asset-api/README.md`, "Residency", states one: a hold keeps what
/// it names, retries what had failed, answers `Pending` while a load of its own is in
/// flight, and never answers with a failure recorded before it was taken. What no hold
/// keeps is let go at once, which is the worst a store may do to a client.
#[derive(Default, Debug)]
struct Store {
    fates: BTreeMap<Asset, Fate>,
    slots: BTreeMap<Asset, Slot>,
    holds: Vec<Held>,
    /// The holds a load of their own failed: what really failed, for the checks.
    failed: BTreeSet<HoldId>,
}

impl Store {
    fn fate(&mut self, asset: Asset, delay: u32, failures: u32) {
        self.fates.insert(asset, Fate { delay, failures });
    }

    fn hold(&mut self, assets: &BTreeSet<Asset>) -> HoldId {
        for &asset in assets {
            let delay = self.fates.get(&asset).map_or(0, |fate| fate.delay);
            let slot = self.slots.entry(asset).or_default();
            slot.holders += 1;
            if !slot.resident && slot.loading.is_none() {
                slot.loading = Some(delay);
            }
        }
        let answer = if self.resident(assets) { Answer::Ready } else { Answer::Pending };
        self.holds.push(Held { assets: assets.clone(), answer, live: true });
        self.holds.len() - 1
    }

    fn release(&mut self, hold: HoldId) {
        let held = &mut self.holds[hold];
        assert!(held.live, "a hold released twice");
        held.live = false;
        for asset in &held.assets {
            let slot = self.slots.get_mut(asset).expect("a held asset has a slot");
            slot.holders -= 1;
            if slot.holders == 0 {
                slot.resident = false;
                slot.loading = None;
            }
        }
    }

    fn has(&self, asset: Asset) -> bool {
        self.slots.get(&asset).is_some_and(|slot| slot.resident)
    }

    fn resident(&self, assets: &BTreeSet<Asset>) -> bool {
        assets.iter().all(|&asset| self.has(asset))
    }

    fn loads(&self, asset: Asset) -> u32 {
        self.slots.get(&asset).map_or(0, |slot| slot.loads)
    }

    /// What the store answers without a hold: a failure recorded stays the answer until
    /// a retry ends.
    fn direct(&self, assets: &BTreeSet<Asset>) -> Answer {
        let failed = |asset: &Asset| self.slots.get(asset).is_some_and(|slot| slot.failed);
        if self.resident(assets) {
            Answer::Ready
        } else if assets.iter().any(failed) {
            Answer::Failed
        } else {
            Answer::Pending
        }
    }

    /// One step of every load in flight.
    fn step(&mut self) {
        let loading: Vec<Asset> = self
            .slots
            .iter()
            .filter(|(_, slot)| slot.loading.is_some())
            .map(|(&asset, _)| asset)
            .collect();
        for asset in loading {
            let failures = self.fates.get(&asset).map_or(0, |fate| fate.failures);
            let slot = self.slots.get_mut(&asset).expect("listed");
            let left = slot.loading.expect("listed");
            if left > 0 {
                slot.loading = Some(left - 1);
                continue;
            }
            slot.loading = None;
            slot.loads += 1;
            if slot.loads > failures {
                slot.resident = true;
                slot.failed = false;
                continue;
            }
            slot.failed = true;
            for (hold, held) in self.holds.iter_mut().enumerate() {
                if held.live && held.answer == Answer::Pending && held.assets.contains(&asset) {
                    held.answer = Answer::Failed;
                    self.failed.insert(hold);
                }
            }
        }
        for hold in 0..self.holds.len() {
            if self.holds[hold].live
                && self.holds[hold].answer == Answer::Pending
                && self.resident(&self.holds[hold].assets)
            {
                self.holds[hold].answer = Answer::Ready;
            }
        }
    }

    fn live(&self) -> usize {
        self.holds.iter().filter(|held| held.live).count()
    }

    fn busy(&self) -> bool {
        self.slots.values().any(|slot| slot.loading.is_some())
    }
}

// ---- The background tasks ----

/// A deterministic generator for the scripts' choices.
#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(0x9E37_79B9_7F4A_7C15 ^ seed.wrapping_mul(0xD6E8_FEB8_6659_FD93))
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn small(&mut self, n: u32) -> u32 {
        u32::try_from(self.below(u64::from(n))).expect("below a u32")
    }
}

#[derive(Debug)]
enum Work {
    /// Takes a try's holds and returns their names.
    Take { id: TryId, sets: Vec<BTreeSet<Asset>> },
    /// Releases what a try's task returned, once it has.
    Release { id: TryId },
    /// Releases the hold on a document's own table by itself.
    ReleaseTable { id: TryId },
}

#[derive(Debug)]
struct Task {
    due: u32,
    seq: u32,
    work: Work,
}

/// The tasks that take a try's holds and release them: each is a step of the store that
/// runs off the client's thread, some rounds after it was spawned. A release awaits the
/// take of its own try, as a task moved into it does, and nothing else orders two tasks.
#[derive(Debug)]
struct Tasks {
    now: u32,
    /// The most rounds a task waits; the wait is drawn up to it.
    spread: u32,
    rng: Rng,
    /// The waits a script sets for the next tasks spawned, in order.
    waits: VecDeque<u32>,
    queue: Vec<Task>,
    /// What each take returned.
    taken: BTreeMap<TryId, Vec<HoldId>>,
    /// The tries whose table's hold was released by itself.
    parted: BTreeSet<TryId>,
    seq: u32,
}

impl Tasks {
    fn new(spread: u32, seed: u64) -> Self {
        Self {
            now: 0,
            spread,
            rng: Rng::new(seed),
            waits: VecDeque::new(),
            queue: Vec::new(),
            taken: BTreeMap::new(),
            parted: BTreeSet::new(),
            seq: 0,
        }
    }

    fn spawn(&mut self, work: Work) {
        let wait = match self.waits.pop_front() {
            Some(wait) => wait,
            None if self.spread == 0 => 0,
            None => self.rng.small(self.spread + 1),
        };
        self.seq += 1;
        self.queue.push(Task { due: self.now + wait, seq: self.seq, work });
    }

    fn run(&mut self, now: u32, store: &mut Store) {
        self.now = now;
        loop {
            let next = (0..self.queue.len())
                .filter(|&index| {
                    let task = &self.queue[index];
                    let free = match &task.work {
                        Work::Take { .. } => true,
                        Work::Release { id } | Work::ReleaseTable { id } => {
                            self.taken.contains_key(id)
                        }
                    };
                    task.due <= now && free
                })
                .min_by_key(|&index| (self.queue[index].due, self.queue[index].seq));
            let Some(index) = next else { break };
            match self.queue.swap_remove(index).work {
                Work::Take { id, sets } => {
                    let holds = sets.iter().map(|set| store.hold(set)).collect();
                    self.taken.insert(id, holds);
                }
                Work::ReleaseTable { id } => {
                    store.release(self.taken[&id][1]);
                    self.parted.insert(id);
                }
                Work::Release { id } => {
                    for (index, &hold) in self.taken[&id].iter().enumerate() {
                        if !(index == 1 && self.parted.contains(&id)) {
                            store.release(hold);
                        }
                    }
                }
            }
        }
    }

    /// The tries whose release is spawned and has not run.
    fn releasing(&self) -> Vec<TryId> {
        self.queue
            .iter()
            .filter_map(|task| match task.work {
                Work::Release { id } | Work::ReleaseTable { id } => Some(id),
                Work::Take { .. } => None,
            })
            .collect()
    }
}

// ---- The rules ----

/// What a full frame that does not name a region does to its count.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Unnamed {
    /// The rule before the second review: it clears the count.
    Clears,
    /// That review's fix, read by the letter: a count of one stands, and a region that
    /// is out is cleared as before.
    OneStays,
    /// The table: a region with a count is left at one, with the full frame behind it.
    LeavesOne,
}

/// What a release of a try's holds waits for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Waits {
    /// Nothing: it is spawned beside the task of the try that took its place.
    Nothing,
    /// The names of the try that took its place, where one did.
    Successor,
    /// The table: the names of every try the client has begun.
    Every,
}

/// The rules of the table that a review asked for, or that this model found, each a
/// field a test unsets to show the run the rule is for.
#[derive(Clone, Copy, Debug)]
struct Rules {
    /// *Tried by a full frame alone* ends where that full frame is pushed: what comes
    /// behind it is tried as for any region. Unset, the rule stands for as long as the
    /// count is one.
    alone_ends_at_the_full_frame: bool,
    unnamed: Unnamed,
    /// An `Assets` adds a hold on its table, and the document's holds stay. Unset, an
    /// `Assets` is a try that takes the place of the region's.
    assets_keep_the_document: bool,
    /// The hold on a document's own table lives as long as its baseline's. Unset, the
    /// first `Assets` replaces it.
    own_table_with_the_document: bool,
    /// An `Assets` whose table has not answered is kept. Unset, it is dropped.
    pending_assets_are_kept: bool,
    /// A try belongs to a document, and a world loads a document from its own try
    /// alone. Unset, a world loads a region's `Relevant` from whatever try the region
    /// has.
    a_try_is_a_documents: bool,
    release_waits: Waits,
    /// A lookup is `pinned` of the try's holds once they are taken. Unset, it is the
    /// store's answer without a hold.
    a_failure_is_a_holds: bool,
    /// At a failure the world that holds the region alone unloads it at its next step.
    neither_after_a_failure: bool,
    /// The prediction world pops a full frame in a step of its own: the frames behind
    /// it enter that world's inbox once it has popped the full frame. Unset, a step of
    /// that world pops whatever has come.
    a_full_frame_steps_alone: bool,
    /// Every resync of the prediction world has its request: a refusal by that world
    /// asks at a region's second failure as at its first. Unset, a second failure asks
    /// for nothing, whatever it was.
    a_resync_has_its_request: bool,
}

impl Rules {
    /// The table as the README states it.
    const TABLE: Self = Self {
        alone_ends_at_the_full_frame: true,
        unnamed: Unnamed::LeavesOne,
        assets_keep_the_document: true,
        own_table_with_the_document: true,
        pending_assets_are_kept: true,
        a_try_is_a_documents: true,
        release_waits: Waits::Every,
        a_failure_is_a_holds: true,
        neither_after_a_failure: true,
        a_full_frame_steps_alone: true,
        a_resync_has_its_request: true,
    };
}

// ---- The client's part ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fault {
    Lookup,
    Limit,
    Bundle,
    Refused,
}

/// A region's standing: the count of its failures, and whether a full frame has been
/// pushed since the first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Standing {
    /// No failure counted.
    Clear,
    /// One failure, and no full frame pushed since: tried by a full frame alone.
    Asked,
    /// One failure, and a full frame pushed since: its next failure puts it out.
    Retried,
    /// Two failures.
    Out(Fault),
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Kind {
    Document(Document),
    /// An `Assets`' table, behind the document try it follows.
    Assets(Table, TryId),
}

/// The holds taken for one change of one region, and what they answered.
#[derive(Debug)]
struct Try {
    region: Region,
    /// A document's stamp, or the tick of the frame that carried an `Assets`: with the
    /// region, the try's name.
    name: u32,
    kind: Kind,
    /// The holds' names, once the task that takes them has returned.
    holds: Option<Vec<HoldId>>,
    /// The answer, taken once and kept.
    answer: Answer,
    /// Nothing of the region names the try any more.
    over: bool,
    /// The try that took its place, if one did.
    successor: Option<TryId>,
    released: bool,
    /// The old rule of an `Assets`: let go whatever a world shows.
    loose: bool,
    /// The `Assets` try that replaced the document's own table, under the rule that
    /// lets one.
    table_dropped: Option<TryId>,
    table_released: bool,
}

impl Try {
    fn sets(&self) -> Vec<BTreeSet<Asset>> {
        match &self.kind {
            Kind::Document(document) => {
                let mut sets = vec![BTreeSet::from([document.baseline])];
                sets.extend(document.table.clone());
                sets
            }
            Kind::Assets(table, _) => vec![table.clone()],
        }
    }
}

#[derive(Debug)]
struct RegionState {
    standing: Standing,
    /// The try of the newest `Relevant`.
    document: Option<TryId>,
    /// The try of the newest `Assets` behind that document.
    assets: Option<TryId>,
}

/// What a world holds of a region.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Shown {
    /// The document try it was loaded from.
    document: TryId,
    /// The stamp of the document the world folded.
    name: u32,
    /// The `Assets` try folded over the document's own table, if one was.
    table: Option<TryId>,
    simulated: bool,
}

#[derive(Default, Debug)]
struct World {
    inbox: VecDeque<Frame>,
    /// The prediction world's alone: the frames that wait behind a full frame it has
    /// yet to pop, in order.
    behind: VecDeque<Frame>,
    shown: BTreeMap<Region, Shown>,
    /// The changes a step reached and could not fold yet, by region, in frame order,
    /// each with its name.
    kept: BTreeMap<Region, Vec<(u32, Change)>>,
    /// The regions a failure left this world holding alone, each with the document it
    /// was loaded from: unloaded at the next step.
    owed: BTreeSet<(Region, TryId)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reason {
    AssetFailure,
    Divergence,
}

/// A failure the client counted, for the checks.
#[derive(Clone, Copy, Debug)]
struct Counted {
    region: Region,
    fault: Fault,
    id: TryId,
    world: Option<usize>,
    /// The region's second failure: it put the region out.
    out: bool,
}

/// A change a world folded from a try, for the checks: a document loaded, or a table
/// folded over one.
#[derive(Clone, Copy, Debug)]
struct Loaded {
    world: usize,
    region: Region,
    id: TryId,
    /// The name of the change the world folded.
    name: u32,
}

#[derive(Default, Debug)]
struct Output {
    /// The regions a full frame was asked for, each with the reason.
    requests: Vec<(Region, Reason)>,
    /// `ClientReady`: each region that came to be loaded in both worlds, with the stamp.
    ready: Vec<(Region, u32)>,
}

#[derive(Debug)]
struct HeldFrames {
    frames: Vec<Frame>,
    /// The client frame that first found the full frame held.
    since: Option<u32>,
}

/// What decides a load beside the store: the sync points that refuse a bundle.
#[derive(Debug)]
struct Oracle {
    rng: Rng,
    /// The chance, in thousandths, that a sync point refuses a bundle.
    refuse: u64,
    /// The refusals a script asks for: the world, the region and the document's stamp.
    scripted: BTreeSet<(usize, Region, u32)>,
    /// The worlds that refuse every document of a region.
    always: BTreeSet<(usize, Region)>,
    /// What was refused, for the checks, and what of it for an entity the world held in
    /// another region.
    refused: BTreeSet<(usize, TryId)>,
    clashed: BTreeSet<(usize, TryId)>,
}

impl Oracle {
    fn refuses(&mut self, world: usize, region: Region, stamp: u32, id: TryId) -> bool {
        let refuse = self.scripted.remove(&(world, region, stamp))
            || self.always.contains(&(world, region))
            || (self.refuse > 0 && self.rng.below(1000) < self.refuse);
        if refuse {
            self.refused.insert((world, id));
        }
        refuse
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Folded {
    Done,
    Wait,
    LeftOut,
}

fn combine(answers: &[Answer]) -> Answer {
    if answers.contains(&Answer::Failed) {
        Answer::Failed
    } else if answers.iter().all(|&answer| answer == Answer::Ready) {
        Answer::Ready
    } else {
        Answer::Pending
    }
}

/// The client's part, from the table: `push` is its rows 1 to 6, of a frame pushed, and
/// `frame` its rows 7 to 15 and 17, of a lookup, of the limit, of a world's fold and of a
/// release. Each function names its rows.
#[derive(Debug)]
struct Client {
    rules: Rules,
    now: u32,
    regions: BTreeMap<Region, RegionState>,
    tries: Vec<Try>,
    held: Option<HeldFrames>,
    worlds: [World; 2],
    /// The document tries acknowledged.
    acknowledged: BTreeSet<TryId>,
    output: Output,
    counted: Vec<Counted>,
    loaded: Vec<Loaded>,
    /// How long the hold that ended at its limit in the last frame had stood.
    limit_after: Option<u32>,
    /// The steps the pacer gives the prediction world in a client frame: one, unless a
    /// script says otherwise.
    steps: u32,
}

impl Client {
    fn new(rules: Rules) -> Self {
        Self {
            rules,
            now: 0,
            regions: BTreeMap::new(),
            tries: Vec::new(),
            held: None,
            worlds: [World::default(), World::default()],
            acknowledged: BTreeSet::new(),
            output: Output::default(),
            counted: Vec::new(),
            loaded: Vec::new(),
            limit_after: None,
            steps: 1,
        }
    }

    fn standing(&self, region: Region) -> Standing {
        self.regions.get(&region).map_or(Standing::Clear, |state| state.standing)
    }

    fn state(&mut self, region: Region) -> &mut RegionState {
        self.regions.entry(region).or_insert(RegionState {
            standing: Standing::Clear,
            document: None,
            assets: None,
        })
    }

    // -- A frame pushed --

    fn push(&mut self, frame: Frame, tasks: &mut Tasks) {
        if frame.full {
            let unnamed: Vec<Region> = self
                .regions
                .keys()
                .copied()
                .filter(|region| !frame.regions.contains_key(region))
                .collect();
            for region in unnamed {
                self.unnamed(region);
            }
        }
        for (&region, change) in &frame.regions {
            match change {
                Change::Relevant(document) => self.relevant(region, document, frame.full, tasks),
                Change::Assets(table) => self.assets(region, frame.tick, table, tasks),
                Change::Irrelevant => self.irrelevant(region),
                Change::Mode(_) => {}
            }
        }
        if frame.full {
            // A second full frame replaces the first and every frame held behind it,
            // and drops what waits behind a full frame the prediction world has yet to
            // pop.
            self.worlds[PREDICTION].behind.clear();
            self.held = Some(HeldFrames { frames: vec![frame], since: None });
        } else if let Some(held) = &mut self.held {
            held.frames.push(frame);
        } else {
            self.deliver(frame);
        }
    }

    /// A frame the hold does not keep, or keeps no longer: into the replicated world's
    /// inbox, and into the prediction world's unless a full frame waits there to be
    /// popped, which is the last frame of its step.
    fn deliver(&mut self, frame: Frame) {
        self.worlds[REPLICATED].inbox.push_back(frame.clone());
        let alone = self.rules.a_full_frame_steps_alone;
        let prediction = &mut self.worlds[PREDICTION];
        if alone && !frame.full && prediction.inbox.iter().any(|queued| queued.full) {
            prediction.behind.push_back(frame);
        } else {
            prediction.inbox.push_back(frame);
        }
    }

    /// Whether the rule *tried by a full frame alone* covers the region.
    fn alone(&self, region: Region) -> bool {
        match self.standing(region) {
            Standing::Asked => true,
            Standing::Retried => !self.rules.alone_ends_at_the_full_frame,
            Standing::Clear | Standing::Out(_) => false,
        }
    }

    /// Rows 2 and 3: a `Relevant`, in a full frame and outside one.
    fn relevant(&mut self, region: Region, document: &Document, full: bool, tasks: &mut Tasks) {
        if !full && self.alone(region) {
            // Neither tried nor folded, and no failure.
            return;
        }
        match self.standing(region) {
            Standing::Asked => {
                self.state(region).standing = Standing::Retried;
                self.document_try(region, document, tasks);
            }
            Standing::Clear | Standing::Retried | Standing::Out(Fault::Limit) => {
                self.document_try(region, document, tasks);
            }
            Standing::Out(_) => {}
        }
    }

    fn document_try(&mut self, region: Region, document: &Document, tasks: &mut Tasks) {
        let id = self.begin(region, document.stamp, Kind::Document(document.clone()), tasks);
        self.end_tries(region, Some(id));
        self.state(region).document = Some(id);
    }

    fn begin(&mut self, region: Region, name: u32, kind: Kind, tasks: &mut Tasks) -> TryId {
        let id = self.tries.len();
        self.tries.push(Try {
            region,
            name,
            kind,
            holds: None,
            answer: Answer::Pending,
            over: false,
            successor: None,
            released: false,
            loose: false,
            table_dropped: None,
            table_released: false,
        });
        tasks.spawn(Work::Take { id, sets: self.tries[id].sets() });
        id
    }

    /// The region's tries are over: `successor` took their place, or nothing did.
    fn end_tries(&mut self, region: Region, successor: Option<TryId>) {
        let state = self.state(region);
        let ended = [state.document.take(), state.assets.take()];
        for id in ended.into_iter().flatten() {
            self.tries[id].over = true;
            self.tries[id].successor = successor;
        }
    }

    /// Row 4: an `Assets`.
    fn assets(&mut self, region: Region, tick: u32, table: &Table, tasks: &mut Tasks) {
        if !matches!(self.standing(region), Standing::Clear | Standing::Retried)
            || self.alone(region)
        {
            return;
        }
        let Some(document) = self.state(region).document else { return };
        let id = self.begin(region, tick, Kind::Assets(table.clone(), document), tasks);
        match self.state(region).assets.replace(id) {
            Some(before) => {
                self.tries[before].over = true;
                self.tries[before].successor = Some(id);
            }
            None if !self.rules.own_table_with_the_document => {
                self.tries[document].table_dropped = Some(id);
            }
            None => {}
        }
        if !self.rules.assets_keep_the_document {
            // The old rule: an `Assets` is a try of its table alone, and a try is over
            // when a newer try of its region has taken its own holds.
            self.tries[document].over = true;
            self.tries[document].successor = Some(id);
            self.tries[document].loose = true;
        }
    }

    /// Row 6: an `Irrelevant`.
    fn irrelevant(&mut self, region: Region) {
        self.end_tries(region, None);
        self.state(region).standing = Standing::Clear;
    }

    /// Row 1: a full frame that does not name the region.
    fn unnamed(&mut self, region: Region) {
        self.end_tries(region, None);
        let rule = self.rules.unnamed;
        let state = self.state(region);
        state.standing = match (rule, state.standing) {
            (_, Standing::Clear) | (Unnamed::Clears, _) => Standing::Clear,
            (Unnamed::OneStays, Standing::Out(_)) => Standing::Clear,
            (Unnamed::OneStays | Unnamed::LeavesOne, _) => Standing::Retried,
        };
    }

    // -- A client frame --

    fn frame(&mut self, store: &Store, tasks: &mut Tasks, oracle: &mut Oracle) -> Output {
        self.now += 1;
        self.limit_after = None;
        for (id, tried) in self.tries.iter_mut().enumerate() {
            if tried.holds.is_none() {
                tried.holds = tasks.taken.get(&id).cloned();
            }
        }
        self.lookups(store);
        self.hold();
        // The replicated world first: one frame a step, and no tick skipped but to a
        // full frame.
        for _ in 0..CATCH_UP {
            let inbox = &mut self.worlds[REPLICATED].inbox;
            if inbox.is_empty() {
                break;
            }
            let through = inbox.iter().rposition(|frame| frame.full).unwrap_or(0);
            let frames: Vec<Frame> = inbox.drain(..=through).collect();
            self.step(REPLICATED, frames, oracle);
        }
        // The prediction world: whatever is in its inbox is due. What waits behind a
        // full frame enters once the step that pops that frame has run.
        for _ in 0..self.steps {
            let frames: Vec<Frame> = self.worlds[PREDICTION].inbox.drain(..).collect();
            self.step(PREDICTION, frames, oracle);
            let prediction = &mut self.worlds[PREDICTION];
            let behind = std::mem::take(&mut prediction.behind);
            prediction.inbox.extend(behind);
        }
        self.releases(tasks);
        std::mem::take(&mut self.output)
    }

    /// A lookup of a try: `pinned` of its holds once the task returned, and before that
    /// what the store answers without them where that is `Ready`.
    fn lookup(&self, id: TryId, store: &Store) -> Answer {
        let tried = &self.tries[id];
        if !self.rules.a_failure_is_a_holds {
            let answers: Vec<Answer> = tried.sets().iter().map(|set| store.direct(set)).collect();
            return combine(&answers);
        }
        match &tried.holds {
            Some(holds) => {
                let answers: Vec<Answer> =
                    holds.iter().map(|&hold| store.holds[hold].answer).collect();
                combine(&answers)
            }
            None if tried.sets().iter().all(|set| store.resident(set)) => Answer::Ready,
            None => Answer::Pending,
        }
    }

    /// Rows 7 and 8: a lookup answers `Ready`, a lookup answers `Failed`.
    fn lookups(&mut self, store: &Store) {
        let regions: Vec<Region> = self.regions.keys().copied().collect();
        for region in regions {
            for document in [true, false] {
                let state = &self.regions[&region];
                let Some(id) = (if document { state.document } else { state.assets }) else {
                    continue;
                };
                if self.tries[id].answer != Answer::Pending {
                    continue;
                }
                let answer = self.lookup(id, store);
                self.tries[id].answer = answer;
                match (answer, self.standing(region)) {
                    (Answer::Ready, Standing::Out(Fault::Limit)) if document => {
                        // Out by the limit, and its content came after all: one more
                        // full frame, and a count of one.
                        self.state(region).standing = Standing::Asked;
                        self.output.requests.push((region, Reason::Divergence));
                    }
                    (Answer::Failed, Standing::Out(Fault::Limit)) => self.end_tries(region, None),
                    (Answer::Failed, _) => self.failed(region, Fault::Lookup, id, None),
                    _ => {}
                }
            }
        }
    }

    /// Row 14: a failure. Counted for a region that is `Clear` or `Retried`, and for no
    /// other.
    fn failed(&mut self, region: Region, fault: Fault, id: TryId, world: Option<usize>) {
        // A refusal by the prediction world resynced it, and every such resync has its
        // request.
        let resynced = self.rules.a_resync_has_its_request
            && fault == Fault::Refused
            && world == Some(PREDICTION);
        let state = self.state(region);
        let document = state.document;
        let out = match state.standing {
            Standing::Clear => {
                state.standing = Standing::Asked;
                let reason =
                    if fault == Fault::Lookup { Reason::AssetFailure } else { Reason::Divergence };
                self.output.requests.push((region, reason));
                false
            }
            Standing::Retried => {
                state.standing = Standing::Out(fault);
                if resynced {
                    self.output.requests.push((region, Reason::Divergence));
                }
                true
            }
            Standing::Asked | Standing::Out(_) => return,
        };
        self.counted.push(Counted { region, fault, id, world, out });
        // In both worlds or in neither: a world that holds the region alone, from the
        // document that failed, unloads it at its next step.
        if let Some(document) = document
            && self.rules.neither_after_a_failure
        {
            let holds = |world: &World| {
                world.shown.get(&region).is_some_and(|shown| shown.document == document)
            };
            match (holds(&self.worlds[PREDICTION]), holds(&self.worlds[REPLICATED])) {
                (true, false) => {
                    self.worlds[PREDICTION].owed.insert((region, document));
                }
                (false, true) => {
                    self.worlds[REPLICATED].owed.insert((region, document));
                }
                _ => {}
            }
        }
        if matches!(self.standing(region), Standing::Out(fault) if fault != Fault::Limit) {
            self.end_tries(region, None);
        }
    }

    /// Row 9: the hold's end, and the limit.
    fn hold(&mut self) {
        let Some(held) = &mut self.held else { return };
        let since = *held.since.get_or_insert(self.now);
        // The hold waits for the tries of the documents its full frame carries, where
        // each is its region's still and the region was not out when it was pushed.
        let waited: Vec<(Region, TryId)> = held.frames[0]
            .regions
            .iter()
            .filter_map(|(&region, change)| {
                let Change::Relevant(document) = change else { return None };
                let state = self.regions.get(&region)?;
                let id = state.document?;
                let tried = &self.tries[id];
                (tried.name == document.stamp
                    && matches!(state.standing, Standing::Clear | Standing::Retried)
                    && tried.answer == Answer::Pending)
                    .then_some((region, id))
            })
            .collect();
        let after = self.now - since;
        if !waited.is_empty() && after < HOLD_LIMIT {
            return;
        }
        if !waited.is_empty() {
            self.limit_after = Some(after);
        }
        for (region, id) in waited {
            self.failed(region, Fault::Limit, id, None);
        }
        let held = self.held.take().expect("checked");
        for frame in held.frames {
            self.deliver(frame);
        }
    }

    /// One step of a world: the unloads a failure left owed, then what was kept, then
    /// the frames due, oldest first. A full frame among them replaces everything before
    /// it. The step's sync point then refuses what it must of the documents folded.
    fn step(&mut self, world: usize, frames: Vec<Frame>, oracle: &mut Oracle) {
        let folded = self.loaded.len();
        let owed = std::mem::take(&mut self.worlds[world].owed);
        for (region, document) in owed {
            let shown = &mut self.worlds[world].shown;
            if shown.get(&region).is_some_and(|shown| shown.document == document) {
                shown.remove(&region);
            }
        }
        let from = frames.iter().rposition(|frame| frame.full);
        if from.is_none() {
            let kept: Vec<Region> = self.worlds[world].kept.keys().copied().collect();
            for region in kept {
                self.settle(world, region, oracle);
            }
        }
        for frame in frames.into_iter().skip(from.unwrap_or(0)) {
            if frame.full {
                // A full frame's step unloads every region and drops what was kept.
                self.worlds[world].kept.clear();
                self.worlds[world].shown.clear();
            }
            for (&region, change) in &frame.regions {
                let here = &mut self.worlds[world];
                match change {
                    Change::Irrelevant => {
                        here.kept.remove(&region);
                        here.shown.remove(&region);
                    }
                    Change::Relevant(document) => {
                        here.kept.insert(region, vec![(document.stamp, change.clone())]);
                    }
                    Change::Assets(_) | Change::Mode(_) => {
                        here.kept.entry(region).or_default().push((frame.tick, change.clone()));
                    }
                }
                self.settle(world, region, oracle);
            }
        }
        self.sync_point(world, folded, oracle);
        self.acknowledge();
    }

    /// The entities the document of a try places.
    fn placed(&self, id: TryId) -> &BTreeSet<Entity> {
        match &self.tries[id].kind {
            Kind::Document(document) => &document.entities,
            Kind::Assets(..) => unreachable!("a region is loaded from a document"),
        }
    }

    /// A step's sync point, as far as entities go. The step's unloads are done, and its
    /// loads run in ascending region order: one whose document places an entity the
    /// world holds in another region by then is refused, a `Refused` fault (row 11), and
    /// what the step folded over it goes with it. `folded` is where the step's own
    /// folds begin in `loaded`.
    fn sync_point(&mut self, world: usize, folded: usize, oracle: &mut Oracle) {
        let loads: BTreeSet<Region> = self.loaded[folded..]
            .iter()
            .filter(|loaded| {
                loaded.world == world && matches!(self.tries[loaded.id].kind, Kind::Document(_))
            })
            .map(|loaded| loaded.region)
            .collect();
        for &region in &loads {
            let shown = &self.worlds[world].shown;
            let Some(id) = shown.get(&region).map(|shown| shown.document) else { continue };
            let clash = shown.iter().any(|(&other, held)| {
                // A higher region the step loads is not loaded yet.
                let loaded = other < region || !loads.contains(&other);
                other != region
                    && loaded
                    && !self.placed(held.document).is_disjoint(self.placed(id))
            });
            if !clash {
                continue;
            }
            self.worlds[world].shown.remove(&region);
            let mut index = 0;
            self.loaded.retain(|loaded| {
                index += 1;
                index <= folded || loaded.world != world || loaded.region != region
            });
            oracle.refused.insert((world, id));
            oracle.clashed.insert((world, id));
            self.failed(region, Fault::Refused, id, Some(world));
        }
    }

    /// Folds what a world keeps of a region, in order, as far as the answers allow.
    fn settle(&mut self, world: usize, region: Region, oracle: &mut Oracle) {
        let Some(kept) = self.worlds[world].kept.remove(&region) else { return };
        let mut rest = Vec::new();
        for (name, change) in kept {
            if !rest.is_empty() {
                // Everything of a region waits behind a change that waits.
                rest.push((name, change));
                continue;
            }
            let folded = match &change {
                Change::Relevant(_) => self.fold_document(world, region, name, oracle),
                Change::Assets(_) => self.fold_assets(world, region, name),
                Change::Mode(simulated) => {
                    // Row 13: folded where the world holds the region, dropped otherwise.
                    if let Some(shown) = self.worlds[world].shown.get_mut(&region) {
                        shown.simulated = *simulated;
                    }
                    Folded::Done
                }
                Change::Irrelevant => Folded::Done,
            };
            if folded == Folded::Wait {
                rest.push((name, change));
            }
        }
        if !rest.is_empty() {
            self.worlds[world].kept.insert(region, rest);
        }
    }

    /// Rows 10 and 11: a world's step reaches a `Relevant`.
    fn fold_document(
        &mut self,
        world: usize,
        region: Region,
        name: u32,
        oracle: &mut Oracle,
    ) -> Folded {
        let Some(id) = self.regions.get(&region).and_then(|state| state.document) else {
            return Folded::LeftOut;
        };
        if self.rules.a_try_is_a_documents && self.tries[id].name != name {
            // The document's try is over: a newer one took its place.
            return Folded::LeftOut;
        }
        if !matches!(self.standing(region), Standing::Clear | Standing::Retried) {
            return Folded::LeftOut;
        }
        let Kind::Document(document) = self.tries[id].kind.clone() else {
            unreachable!("a region's document try is a document's")
        };
        match self.tries[id].answer {
            Answer::Pending => return Folded::Wait,
            Answer::Failed => return Folded::LeftOut,
            Answer::Ready => {}
        }
        if !document.sound {
            self.failed(region, Fault::Bundle, id, None);
            return Folded::LeftOut;
        }
        if oracle.refuses(world, region, name, id) {
            self.failed(region, Fault::Refused, id, Some(world));
            return Folded::LeftOut;
        }
        self.loaded.push(Loaded { world, region, id, name });
        let shown = Shown { document: id, name, table: None, simulated: document.simulated };
        self.worlds[world].shown.insert(region, shown);
        Folded::Done
    }

    /// Row 12: a world's step reaches an `Assets`.
    fn fold_assets(&mut self, world: usize, region: Region, name: u32) -> Folded {
        let Some(state) = self.regions.get(&region) else { return Folded::LeftOut };
        let (Some(id), Some(document)) = (state.assets, state.document) else {
            return Folded::LeftOut;
        };
        if self.tries[id].name != name
            || !matches!(state.standing, Standing::Clear | Standing::Retried)
        {
            return Folded::LeftOut;
        }
        let answer = self.tries[id].answer;
        let Some(shown) = self.worlds[world].shown.get_mut(&region) else {
            return Folded::LeftOut;
        };
        if shown.document != document {
            return Folded::LeftOut;
        }
        match answer {
            Answer::Ready => {
                shown.table = Some(id);
                self.loaded.push(Loaded { world, region, id, name });
                Folded::Done
            }
            Answer::Pending if self.rules.pending_assets_are_kept => Folded::Wait,
            Answer::Pending | Answer::Failed => Folded::LeftOut,
        }
    }

    /// Row 15: both worlds hold the region from one document.
    fn acknowledge(&mut self) {
        for (&region, state) in &mut self.regions {
            let Some(id) = state.document else { continue };
            let both = self
                .worlds
                .iter()
                .all(|world| world.shown.get(&region).is_some_and(|shown| shown.document == id));
            if both && self.acknowledged.insert(id) {
                self.output.ready.push((region, self.tries[id].name));
                if state.standing == Standing::Retried {
                    state.standing = Standing::Clear;
                }
            }
        }
    }

    /// Whether a world shows what was loaded from a try.
    fn shows(&self, id: TryId) -> bool {
        self.worlds.iter().any(|world| {
            world.shown.values().any(|shown| shown.document == id || shown.table == Some(id))
        })
    }

    /// Row 17: a try's holds are released. The try is over, no world shows what was loaded
    /// from it, and every try's task has returned its names.
    fn releases(&mut self, tasks: &mut Tasks) {
        let returned = self.tries.iter().all(|tried| tried.holds.is_some());
        for id in 0..self.tries.len() {
            let tried = &self.tries[id];
            if tried.released {
                continue;
            }
            if let Some(next) = tried.table_dropped
                && !tried.table_released
                && !tried.over
                && tried.holds.is_some()
                && self.tries[next].holds.is_some()
            {
                // The rule that lets the first `Assets` replace a document's own table.
                let shown = self.worlds.iter().any(|world| {
                    world.shown.values().any(|shown| shown.document == id && shown.table.is_none())
                });
                if !shown {
                    self.tries[id].table_released = true;
                    tasks.spawn(Work::ReleaseTable { id });
                }
                continue;
            }
            if !tried.over {
                continue;
            }
            let shown = self.shows(id) && !tried.loose;
            let waited = match self.rules.release_waits {
                Waits::Nothing => true,
                Waits::Successor => {
                    tried.successor.is_none_or(|next| self.tries[next].holds.is_some())
                }
                Waits::Every => returned,
            };
            if !shown && waited {
                self.tries[id].released = true;
                tasks.spawn(Work::Release { id });
            }
        }
    }

    /// Row 16: a re-join. The hold and both inboxes are emptied, with what waits behind a
    /// full frame, and what a world kept is dropped; the counts, what is out and the
    /// tries stand.
    fn rejoin(&mut self) {
        self.held = None;
        for world in &mut self.worlds {
            world.inbox.clear();
            world.behind.clear();
            world.kept.clear();
        }
    }

    /// Row 18: the client's end. Every try is over and every hold released.
    fn end(&mut self, tasks: &mut Tasks) {
        for id in 0..self.tries.len() {
            self.tries[id].over = true;
            if !self.tries[id].released {
                self.tries[id].released = true;
                tasks.spawn(Work::Release { id });
            }
        }
        for state in self.regions.values_mut() {
            state.document = None;
            state.assets = None;
        }
    }

    /// The table a world shows for a region it holds.
    fn table_shown(&self, shown: &Shown) -> Option<Table> {
        match shown.table {
            Some(id) => match &self.tries[id].kind {
                Kind::Assets(table, _) => Some(table.clone()),
                Kind::Document(_) => unreachable!("a table folded over a document is an `Assets`'"),
            },
            None => match &self.tries[shown.document].kind {
                Kind::Document(document) => document.table.clone(),
                Kind::Assets(..) => unreachable!("a region is loaded from a document"),
            },
        }
    }
}

// ---- A run, and what holds at every step ----

fn expect(holds: bool, what: impl FnOnce() -> String) -> Result<(), String> {
    if holds { Ok(()) } else { Err(what()) }
}

/// A client with its store, its tasks and its worlds' sync points, and the checks.
#[derive(Debug)]
struct Run {
    store: Store,
    tasks: Tasks,
    oracle: Oracle,
    client: Client,
    round: u32,
    /// Everything the client's frames returned.
    requests: Vec<(Region, Reason)>,
    ready: Vec<(Region, u32)>,
    /// How many of the client's counted failures and of its worlds' loads are checked.
    counted: usize,
    loaded: usize,
    /// The real failures of each region since its count was last clear.
    faults: BTreeMap<Region, u32>,
    /// The tries a failure was counted for.
    charged: BTreeSet<TryId>,
    /// The tries that answered before their task returned, and those of them that did
    /// while a release of a version they name was on its way: the one case the table
    /// does not cover (*What a release cannot wait for*).
    direct: BTreeSet<TryId>,
    raced: BTreeSet<TryId>,
    /// A re-join whose full frame has yet to be pushed: the worlds hold what they held.
    rejoined: bool,
    /// The documents full frames carried, each by its region and stamp.
    full: BTreeSet<(Region, u32)>,
    ended: bool,
}

impl Run {
    fn new(rules: Rules) -> Self {
        Self::seeded(rules, 0, 0)
    }

    fn seeded(rules: Rules, spread: u32, seed: u64) -> Self {
        Self {
            store: Store::default(),
            tasks: Tasks::new(spread, seed ^ 0x7a5c),
            oracle: Oracle {
                rng: Rng::new(seed ^ 0x51c),
                refuse: 0,
                scripted: BTreeSet::new(),
                always: BTreeSet::new(),
                refused: BTreeSet::new(),
                clashed: BTreeSet::new(),
            },
            client: Client::new(rules),
            round: 0,
            requests: Vec::new(),
            ready: Vec::new(),
            counted: 0,
            loaded: 0,
            faults: BTreeMap::new(),
            charged: BTreeSet::new(),
            direct: BTreeSet::new(),
            raced: BTreeSet::new(),
            rejoined: false,
            full: BTreeSet::new(),
            ended: false,
        }
    }

    fn push(&mut self, frame: Frame) -> Result<(), String> {
        self.rejoined &= !frame.full;
        if frame.full {
            for (&region, change) in &frame.regions {
                if let Change::Relevant(document) = change {
                    self.full.insert((region, document.stamp));
                }
            }
        }
        self.client.push(frame, &mut self.tasks);
        self.check(false)
    }

    fn rejoin(&mut self) {
        self.client.rejoin();
        self.rejoined = true;
    }

    /// One round: the loads step, the tasks that are due run, and the client's frame.
    fn frame(&mut self) -> Result<Output, String> {
        self.idle();
        self.residency()?;
        let releasing = self.tasks.releasing();
        let counted = self.client.counted.len();
        let limited: BTreeSet<Region> = self
            .client
            .regions
            .iter()
            .filter(|(_, state)| state.standing == Standing::Out(Fault::Limit))
            .map(|(&region, _)| region)
            .collect();
        let output = self.client.frame(&self.store, &mut self.tasks, &mut self.oracle);
        self.asks(counted, &limited, &output)?;
        for ready in &output.ready {
            expect(!self.ready.contains(ready), || {
                format!(
                    "region {}: the document stamped {} is acknowledged twice",
                    ready.0, ready.1
                )
            })?;
        }
        for (id, tried) in self.client.tries.iter().enumerate() {
            if tried.answer == Answer::Ready && tried.holds.is_none() && self.direct.insert(id) {
                let sets = tried.sets();
                let shares = |old: &TryId| {
                    let theirs = self.client.tries[*old].sets();
                    theirs.iter().any(|a| sets.iter().any(|b| !a.is_disjoint(b)))
                };
                if releasing.iter().any(shares) {
                    self.raced.insert(id);
                }
            }
        }
        self.requests.extend(output.requests.iter().copied());
        self.ready.extend(output.ready.iter().copied());
        self.loads()?;
        self.check(true)?;
        Ok(output)
    }

    /// A frame asks where a row of the table asks, and nowhere else: at a region's
    /// first failure, with the reason its fault has (row 14); at a second failure that
    /// was the prediction world's refusal, which resynced that world (row 14); and when
    /// a region out by the limit has its content answer (row 7). `counted` is where the
    /// frame's own failures begin, and `limited` the regions out by the limit before it.
    fn asks(
        &self,
        counted: usize,
        limited: &BTreeSet<Region>,
        output: &Output,
    ) -> Result<(), String> {
        let mut owed: Vec<(Region, Reason, bool)> = Vec::new();
        for counted in &self.client.counted[counted..] {
            let resynced = counted.fault == Fault::Refused && counted.world == Some(PREDICTION);
            if !counted.out || resynced {
                let reason = if counted.fault == Fault::Lookup {
                    Reason::AssetFailure
                } else {
                    Reason::Divergence
                };
                owed.push((counted.region, reason, counted.out));
            }
        }
        for &(region, reason) in &output.requests {
            let found = owed.iter().position(|&(owes, with, _)| (owes, with) == (region, reason));
            if let Some(index) = found {
                owed.swap_remove(index);
            } else {
                expect(reason == Reason::Divergence && limited.contains(&region), || {
                    format!(
                        "region {region}: a full frame is asked for, {reason:?}, and no row asks"
                    )
                })?;
            }
        }
        match owed.first() {
            None => Ok(()),
            Some(&(region, _, true)) => Err(format!(
                "region {region}: the prediction world is resynced and no full frame is asked for"
            )),
            Some(&(region, reason, false)) => Err(format!(
                "region {region}: a first failure asks for nothing, and owes {reason:?}"
            )),
        }
    }

    /// A round with no client frame.
    fn idle(&mut self) {
        self.round += 1;
        self.store.step();
        self.tasks.run(self.round, &mut self.store);
    }

    fn end(&mut self) -> Result<(), String> {
        self.client.end(&mut self.tasks);
        self.ended = true;
        for _ in 0..64 {
            self.idle();
        }
        expect(self.store.live() == 0, || format!("{} holds outlive the client", self.store.live()))
    }

    fn shown(&self, world: usize, region: Region) -> Option<(u32, Option<Table>)> {
        let shown = self.client.worlds[world].shown.get(&region)?;
        Some((shown.name, self.client.table_shown(shown)))
    }

    /// What both worlds hold of a region, where they hold the same.
    fn both(&self, region: Region) -> Result<Option<(u32, Option<Table>)>, String> {
        let shown = [self.shown(PREDICTION, region), self.shown(REPLICATED, region)];
        expect(shown[0] == shown[1], || {
            format!(
                "region {region}: the prediction world holds {:?} and the replicated world {:?}",
                shown[0], shown[1]
            )
        })?;
        Ok(shown[0].clone())
    }

    fn expect_both(
        &self,
        region: Region,
        stamp: u32,
        assets: Option<&[Asset]>,
    ) -> Result<(), String> {
        let wanted = Some((stamp, assets.map(table)));
        let shown = self.both(region)?;
        expect(shown == wanted, || {
            format!(
                "region {region}: both worlds hold {shown:?}, and the script ends on {wanted:?}"
            )
        })
    }

    fn expect_neither(&self, region: Region) -> Result<(), String> {
        let shown = self.both(region)?;
        expect(shown.is_none(), || format!("region {region}: held, as {shown:?}"))
    }

    fn expect_standing(&self, region: Region, standing: Standing) -> Result<(), String> {
        let stands = self.client.standing(region);
        expect(stands == standing, || {
            format!("region {region}: its standing is {stands:?}, and the script says {standing:?}")
        })
    }

    fn expect_requests(&self, requests: &[(Region, Reason)]) -> Result<(), String> {
        expect(self.requests == requests, || {
            format!("the client asked for {:?}, and the script says {requests:?}", self.requests)
        })
    }

    /// The live holds of the store that are a try's of `region`.
    fn holds_of(&self, region: Region) -> usize {
        self.client
            .tries
            .iter()
            .filter(|tried| tried.region == region)
            .filter_map(|tried| tried.holds.as_ref())
            .flatten()
            .filter(|&&hold| self.store.holds[hold].live)
            .count()
    }

    fn expect_holds(&self, region: Region, holds: usize) -> Result<(), String> {
        let live = self.holds_of(region);
        expect(live == holds, || {
            format!("region {region}: {live} holds are live, and the script says {holds}")
        })
    }

    /// None is released that a shown or tried region needs: what a world shows is
    /// resident in the store, its baseline and the table it shows, and the holds of a
    /// try a region has are live.
    fn residency(&self) -> Result<(), String> {
        if self.ended {
            return Ok(());
        }
        let client = &self.client;
        for (index, world) in client.worlds.iter().enumerate() {
            for (&region, shown) in &world.shown {
                if self.raced.contains(&shown.document)
                    || shown.table.is_some_and(|id| self.raced.contains(&id))
                {
                    continue;
                }
                let Kind::Document(document) = &client.tries[shown.document].kind else {
                    unreachable!("a region is loaded from a document")
                };
                let mut needed = BTreeSet::from([document.baseline]);
                needed.extend(client.table_shown(shown).into_iter().flatten());
                for asset in needed {
                    expect(self.store.has(asset), || {
                        format!(
                            "region {region}: world {index} shows it and the store has let go \
                             of version {asset}"
                        )
                    })?;
                }
            }
        }
        for (&region, state) in &client.regions {
            for id in [state.document, state.assets].into_iter().flatten() {
                let parted = self.tasks.parted.contains(&id);
                let mut holds = client.tries[id].holds.iter().flatten().enumerate();
                let live = holds
                    .all(|(index, &hold)| self.store.holds[hold].live || (index == 1 && parted));
                expect(live, || {
                    format!("region {region}: a hold of its own try {id} is released")
                })?;
            }
        }
        Ok(())
    }

    /// What a world folded in the last frame, it folded from the try of that change
    /// and from versions the store has.
    fn loads(&mut self) -> Result<(), String> {
        while self.loaded < self.client.loaded.len() {
            let Loaded { world, region, id, name } = self.client.loaded[self.loaded];
            self.loaded += 1;
            let tried = &self.client.tries[id];
            expect(tried.region == region && tried.name == name, || {
                format!(
                    "world {world}, region {region}: the document stamped {name} was loaded \
                     from the try of the one stamped {}",
                    tried.name
                )
            })?;
            if self.raced.contains(&id) {
                continue;
            }
            for asset in tried.sets().into_iter().flatten() {
                expect(self.store.has(asset), || {
                    format!(
                        "region {region}: world {world} loads it and the store has let go of \
                         version {asset}"
                    )
                })?;
            }
        }
        Ok(())
    }

    /// What holds after every push and every frame.
    fn check(&mut self, framed: bool) -> Result<(), String> {
        self.residency()?;
        let client = &self.client;
        // No hold outlives what it was taken for, but while a try's task is out.
        if framed && client.tries.iter().all(|tried| tried.holds.is_some()) {
            for (id, tried) in client.tries.iter().enumerate() {
                expect(!tried.over || tried.released || client.shows(id), || {
                    format!(
                        "region {}: the holds of try {id} outlive what they were taken for",
                        tried.region
                    )
                })?;
            }
        }
        // A world shows a region from one document's own try, and a table of that
        // document.
        for (index, world) in client.worlds.iter().enumerate() {
            for (&region, shown) in &world.shown {
                let tried = &client.tries[shown.document];
                expect(tried.region == region && tried.name == shown.name, || {
                    format!("world {index}, region {region}: shown from another document's try")
                })?;
                let own = shown.table.is_none_or(|table| {
                    matches!(client.tries[table].kind, Kind::Assets(_, of) if of == shown.document)
                });
                expect(own, || {
                    format!("world {index}, region {region}: a table of another document is shown")
                })?;
            }
        }
        // A failure is counted once a try, for something that failed.
        while self.counted < client.counted.len() {
            let counted = client.counted[self.counted];
            self.counted += 1;
            let tried = &client.tries[counted.id];
            let mut holds = tried.holds.iter().flatten();
            let real = match counted.fault {
                Fault::Lookup => holds.any(|hold| self.store.failed.contains(hold)),
                Fault::Limit => {
                    client.limit_after.is_some_and(|after| after >= HOLD_LIMIT)
                        && holds.all(|&hold| self.store.holds[hold].answer != Answer::Failed)
                }
                Fault::Bundle => matches!(&tried.kind, Kind::Document(document) if !document.sound),
                Fault::Refused => counted
                    .world
                    .is_some_and(|world| self.oracle.refused.contains(&(world, counted.id))),
            };
            expect(real, || {
                format!(
                    "region {}: a {:?} failure is counted for try {} and nothing of it failed",
                    counted.region, counted.fault, counted.id
                )
            })?;
            expect(self.charged.insert(counted.id), || {
                format!("region {}: try {} is counted twice", counted.region, counted.id)
            })?;
            // A refusal for an entity held elsewhere is never of a full frame's own
            // document: that frame is the last of its step, which unloads every region
            // before it loads any.
            let clashed = counted
                .world
                .is_some_and(|world| self.oracle.clashed.contains(&(world, counted.id)));
            expect(!clashed || !self.full.contains(&(tried.region, tried.name)), || {
                format!(
                    "region {}: a full frame's own document is refused for an entity a \
                     document behind it placed",
                    counted.region
                )
            })?;
            *self.faults.entry(counted.region).or_default() += 1;
        }
        // No region is out without two failures, and none has a count without one.
        for (&region, state) in &client.regions {
            let faults = self.faults.entry(region).or_default();
            let least = match state.standing {
                Standing::Clear => {
                    *faults = 0;
                    0
                }
                Standing::Asked | Standing::Retried => 1,
                Standing::Out(_) => 2,
            };
            expect(*faults >= least, || {
                format!(
                    "region {region}: its standing is {:?} after {faults} failures",
                    state.standing
                )
            })?;
        }
        // Both worlds hold a region or neither does, but while one world has yet to
        // reach what the other folded, an unload is owed, or a re-join waits for its
        // full frame. The replicated world is the one behind after a hold, and the
        // prediction world for the frames behind a full frame it has yet to pop.
        if framed && !self.rejoined {
            let regions: BTreeSet<Region> =
                client.worlds.iter().flat_map(|world| world.shown.keys().copied()).collect();
            for region in regions {
                let names = |frame: &Frame| frame.full || frame.regions.contains_key(&region);
                let behind =
                    client.worlds.iter().any(|world| {
                        world.inbox.iter().chain(&world.behind).any(names)
                            || world.kept.contains_key(&region)
                    }) || client.held.as_ref().is_some_and(|held| held.frames.iter().any(names));
                let owed = client
                    .worlds
                    .iter()
                    .any(|world| world.owed.iter().any(|&(owed, _)| owed == region));
                let of = |world: usize| {
                    client.worlds[world].shown.get(&region).map(|shown| shown.document)
                };
                expect(of(PREDICTION) == of(REPLICATED) || behind || owed, || {
                    format!(
                        "region {region}: one world holds it and the other does not, with \
                         nothing left to fold"
                    )
                })?;
            }
        }
        Ok(())
    }
}

// ---- The server ----

#[derive(Clone, Debug)]
struct Content {
    baseline: Asset,
    table: Option<Table>,
    simulated: bool,
}

/// A server, as one client sees it: which regions it wants the client to have, what it
/// has sent of each, and the frames it cuts.
#[derive(Debug)]
struct Server {
    tick: u32,
    wanted: BTreeSet<Region>,
    /// The regions sent, each with its document's stamp.
    interest: BTreeMap<Region, u32>,
    content: BTreeMap<Region, Content>,
    /// The changes that wait for a frame, one a region a frame.
    queued: BTreeMap<Region, VecDeque<Change>>,
    /// The regions a full frame left out, each until the tick it may enter again.
    unavailable: BTreeMap<Region, u32>,
    /// The tick a full frame of the server's own is cut at.
    full_at: Option<u32>,
    /// A client asked for a full frame, and the tick the last such frame was cut at.
    requested: bool,
    asked_at: Option<u32>,
    /// The regions the next full frame leaves out.
    leave_out: BTreeSet<Region>,
    /// Whether every full frame leaves `leave_out` out, and not the next alone.
    always: bool,
    /// The chance, in hundredths, that a document cannot be built into a bundle.
    unsound: u64,
    /// Where each entity that roams resides: a document places those of its region.
    roamers: Vec<Region>,
    /// How often each region entered outside a full frame.
    entries: BTreeMap<Region, u32>,
    rng: Rng,
    fulls: u32,
}

impl Server {
    fn new(seed: u64) -> Self {
        Self {
            tick: 0,
            wanted: BTreeSet::new(),
            interest: BTreeMap::new(),
            content: BTreeMap::new(),
            queued: BTreeMap::new(),
            unavailable: BTreeMap::new(),
            full_at: None,
            requested: false,
            asked_at: None,
            leave_out: BTreeSet::new(),
            always: false,
            unsound: 0,
            roamers: Vec::new(),
            entries: BTreeMap::new(),
            rng: Rng::new(seed ^ 0x5e7),
            fulls: 0,
        }
    }

    fn document(&mut self, region: Region, stamp: u32) -> Document {
        let sound = !(self.unsound > 0 && self.rng.chance(self.unsound));
        let content = &self.content[&region];
        let entities = (0..).zip(&self.roamers).filter(|&(_, &at)| at == region);
        Document {
            stamp,
            baseline: content.baseline,
            table: content.table.clone(),
            simulated: content.simulated,
            sound,
            entities: entities.map(|(entity, _)| entity).collect(),
        }
    }

    /// The server cuts a full frame of its own at the next tick.
    fn cut(&mut self) {
        self.full_at = Some(self.tick + 1);
    }

    /// The region's table is replaced: an `Assets` to a client that has its document.
    fn widen(&mut self, region: Region, table: Table) {
        self.content.get_mut(&region).expect("a region with content").table = Some(table.clone());
        if self.interest.contains_key(&region) {
            self.queued.entry(region).or_default().push_back(Change::Assets(table));
        }
    }

    fn mode(&mut self, region: Region, simulated: bool) {
        self.content.get_mut(&region).expect("a region with content").simulated = simulated;
        if self.interest.contains_key(&region) {
            self.queued.entry(region).or_default().push_back(Change::Mode(simulated));
        }
    }

    /// The next tick's frame.
    fn step(&mut self) -> Frame {
        self.tick += 1;
        let tick = self.tick;
        let asked = self.requested && self.asked_at.is_none_or(|at| tick >= at + ASK_SPACING);
        if asked || self.full_at.is_some_and(|at| at <= tick) {
            if self.requested {
                self.requested = false;
                self.asked_at = Some(tick);
            }
            self.full_at = None;
            self.fulls += 1;
            let mut frame = Frame::full(tick);
            let out = if self.always {
                self.leave_out.clone()
            } else {
                std::mem::take(&mut self.leave_out)
            };
            self.interest.clear();
            // What was stamped at or before a full frame's tick is in the frame.
            self.queued.clear();
            for region in self.wanted.clone() {
                if out.contains(&region) {
                    self.unavailable.insert(region, tick + CUT_RETRY);
                    continue;
                }
                self.interest.insert(region, tick);
                let document = self.document(region, tick);
                frame.regions.insert(region, Change::Relevant(document));
            }
            return frame;
        }
        for region in self.wanted.clone() {
            let waits = self.unavailable.get(&region).is_some_and(|&until| until > tick);
            if !self.interest.contains_key(&region) && !waits {
                self.unavailable.remove(&region);
                self.interest.insert(region, tick);
                *self.entries.entry(region).or_default() += 1;
                let document = self.document(region, tick);
                self.queued.entry(region).or_default().push_back(Change::Relevant(document));
            }
        }
        let left: Vec<Region> =
            self.interest.keys().copied().filter(|region| !self.wanted.contains(region)).collect();
        for region in left {
            self.interest.remove(&region);
            self.queued.entry(region).or_default().push_back(Change::Irrelevant);
        }
        let mut frame = Frame::delta(tick);
        for (&region, queue) in &mut self.queued {
            if let Some(change) = queue.pop_front() {
                frame.regions.insert(region, change);
            }
        }
        frame
    }

    fn quiet(&self) -> bool {
        self.full_at.is_none()
            && !self.requested
            && self.queued.values().all(VecDeque::is_empty)
            && self.wanted.iter().all(|region| self.interest.contains_key(region))
    }
}

// ---- A session: the server, the frames on their way, and a run ----

/// How often a round of a seeded session does each thing, in hundredths, and what its
/// content is like.
#[derive(Clone, Copy, Debug)]
struct Script {
    rounds: u32,
    regions: Region,
    /// A region opens or closes.
    flap: u64,
    /// A region's table is replaced.
    widen: u64,
    /// A region's mode changes.
    mode: u64,
    /// The server cuts a full frame nobody asked for.
    full: u64,
    /// Such a frame leaves one wanted region out.
    leave_out: u64,
    /// The client re-joins.
    rejoin: u64,
    /// The client runs a frame in a round.
    frames: u64,
    /// The most rounds a frame is on its way, and a task waits.
    delay: u32,
    /// An asset's first load fails; every load of it fails; it loads past the limit.
    once: u64,
    always: u64,
    slow: u64,
    /// The chance, in thousandths, that a sync point refuses a bundle, and in
    /// hundredths that a document builds no bundle.
    refuse: u64,
    unsound: u64,
    /// One of the server's two roaming entities moves to another region, which the
    /// server then wants the client to have, one time in two.
    roam: u64,
    /// The pacer gives the prediction world no step in a client frame.
    stall: u64,
}

impl Script {
    /// Nothing happens but what a test does by hand.
    const STILL: Self = Self {
        rounds: 0,
        regions: 4,
        flap: 0,
        widen: 0,
        mode: 0,
        full: 0,
        leave_out: 0,
        rejoin: 0,
        frames: 100,
        delay: 0,
        once: 0,
        always: 0,
        slow: 0,
        refuse: 0,
        unsound: 0,
        roam: 0,
        stall: 0,
    };

    /// Content that is sound: every load ends well and within the limit, every bundle
    /// builds and no sync point refuses one.
    const SOUND: Self = Self {
        rounds: 400,
        regions: 5,
        flap: 12,
        widen: 10,
        mode: 5,
        full: 2,
        leave_out: 30,
        rejoin: 1,
        frames: 70,
        delay: 3,
        ..Self::STILL
    };

    /// Content that fails in every way the table names.
    const ROUGH: Self =
        Self { once: 12, always: 6, slow: 8, refuse: 25, unsound: 3, ..Self::SOUND };

    /// Content that fails, in a world whose entities cross between regions, on a client
    /// whose prediction world does not step in every frame.
    const ROAMING: Self = Self { roam: 40, stall: 30, ..Self::ROUGH };
}

struct Session {
    run: Run,
    server: Server,
    script: Script,
    rng: Rng,
    /// The frames on their way, each with the round it arrives in.
    flight: VecDeque<(u32, Frame)>,
    next_asset: Asset,
}

impl Session {
    /// A session whose server wants region zero, the player's own, and cuts the join's
    /// full frame at its first tick. Region `r`'s baseline is version `r`.
    fn new(rules: Rules, script: Script, seed: u64) -> Self {
        let mut session = Self {
            run: Run::seeded(rules, script.delay, seed),
            server: Server::new(seed),
            script,
            rng: Rng::new(seed),
            flight: VecDeque::new(),
            next_asset: 1000,
        };
        session.run.oracle.refuse = script.refuse;
        session.server.unsound = script.unsound;
        if script.roam > 0 {
            session.server.roamers = vec![1 % script.regions, 2 % script.regions];
        }
        for region in 0..script.regions {
            let baseline = Asset::from(region);
            session.fate(baseline);
            let table = session.rng.chance(60).then(|| session.fresh(region));
            session.server.content.insert(region, Content { baseline, table, simulated: true });
        }
        session.server.wanted.insert(0);
        session.server.cut();
        session
    }

    /// Draws what becomes of an asset's loads.
    fn fate(&mut self, asset: Asset) {
        let script = self.script;
        let mut delay = self.rng.small(4);
        if self.rng.chance(script.slow) {
            delay += 2 * HOLD_LIMIT;
        }
        let failures = if self.rng.chance(script.always) {
            u32::MAX
        } else {
            u32::from(self.rng.chance(script.once))
        };
        self.run.store.fate(asset, delay, failures);
    }

    /// A table for `region`: one version two regions share, and one of its own.
    fn fresh(&mut self, region: Region) -> Table {
        let shared = 500 + Asset::from(region % 2);
        if !self.run.store.fates.contains_key(&shared) {
            self.fate(shared);
        }
        self.next_asset += 1;
        self.fate(self.next_asset);
        table(&[shared, self.next_asset])
    }

    /// What the script does in a round.
    fn op(&mut self) {
        let script = self.script;
        let region = Region::try_from(self.rng.below(u64::from(script.regions))).expect("small");
        // Region zero is the player's own and stays.
        if self.rng.chance(script.flap) && region != 0 && !self.server.wanted.remove(&region) {
            self.server.wanted.insert(region);
        }
        if self.rng.chance(script.widen) {
            let table = self.fresh(region);
            self.server.widen(region, table);
        }
        if self.rng.chance(script.mode) {
            let simulated = self.rng.chance(50);
            self.server.mode(region, simulated);
        }
        if self.rng.chance(script.full) {
            if self.rng.chance(script.leave_out) && region != 0 {
                self.server.leave_out.insert(region);
            }
            self.server.cut();
        }
        if self.rng.chance(script.rejoin) {
            self.rejoin();
        }
        // The draws below are a roaming script's alone, so the others' runs stand.
        if script.roam > 0 && self.rng.chance(script.roam) {
            let entity = usize::from(self.rng.chance(50));
            self.server.roamers[entity] = region;
            if region != 0 && self.rng.chance(50) {
                self.server.wanted.insert(region);
            }
        }
    }

    /// The binary dialled again: what was on its way is the old session's, and the
    /// server begins with a full frame.
    fn rejoin(&mut self) {
        self.flight.clear();
        self.run.rejoin();
        self.server.interest.clear();
        self.server.queued.clear();
        self.server.requested = false;
        self.server.cut();
    }

    /// One round: the server's tick, the frames that arrive, and perhaps a client frame.
    fn round(&mut self, scripted: bool) -> Result<(), String> {
        let mut wait = 0;
        let mut framed = true;
        self.run.client.steps = 1;
        if scripted {
            self.op();
            wait = self.rng.small(self.script.delay + 1);
            framed = self.rng.chance(self.script.frames);
            if self.script.stall > 0 && self.rng.chance(self.script.stall) {
                self.run.client.steps = 0;
            }
        }
        let frame = self.server.step();
        let last = self.flight.back().map_or(0, |&(at, _)| at);
        self.flight.push_back(((self.run.round + 1 + wait).max(last), frame));
        while self.flight.front().is_some_and(|&(at, _)| at <= self.run.round + 1) {
            let (_, frame) = self.flight.pop_front().expect("checked");
            self.run.push(frame)?;
        }
        if framed {
            let output = self.run.frame()?;
            if !output.requests.is_empty() {
                self.server.requested = true;
            }
        } else {
            self.run.idle();
        }
        Ok(())
    }

    fn rounds(&mut self, count: u32) -> Result<(), String> {
        (0..count).try_for_each(|_| self.round(false))
    }

    /// The script, then quiet rounds until nothing moves, then what holds at the end.
    fn play(&mut self) -> Result<(), String> {
        for _ in 0..self.script.rounds {
            self.round(true)?;
        }
        self.settle()
    }

    fn still(&self) -> bool {
        let client = &self.run.client;
        self.server.quiet()
            && self.flight.is_empty()
            && client.held.is_none()
            && client.worlds.iter().all(|world| {
                world.inbox.is_empty() && world.behind.is_empty() && world.owed.is_empty()
            })
            && self.run.tasks.queue.is_empty()
            && !self.run.store.busy()
            && client.tries.iter().all(|tried| tried.over || tried.answer != Answer::Pending)
    }

    /// Quiet rounds until nothing moves, then what holds at the end.
    fn settle(&mut self) -> Result<(), String> {
        let asked = self.run.requests.len();
        let mut rounds = 0;
        let mut still = 0;
        while still < 3 {
            self.round(false)?;
            still = if self.still() { still + 1 } else { 0 };
            rounds += 1;
            let after = self.run.requests.len() - asked;
            expect(rounds <= 600, || {
                format!("not quiet after {rounds} rounds, with {after} full frames asked for")
            })?;
        }
        // Once the script is quiet a client asks for one full frame a region at the
        // most, one more for a region that was out by the limit, and one more where the
        // prediction world's refusal put the region out.
        let after = self.run.requests.len() - asked;
        expect(after <= 3 * usize::from(self.script.regions), || {
            format!("{after} full frames asked for after the script was quiet")
        })?;
        let client = &self.run.client;
        for (&region, state) in &client.regions {
            let shown = [self.run.shown(PREDICTION, region), self.run.shown(REPLICATED, region)];
            let Some(&stamp) = self.server.interest.get(&region) else {
                expect(shown.iter().all(Option::is_none) && state.document.is_none(), || {
                    format!("region {region}: held, and the server sent it away")
                })?;
                continue;
            };
            let content = &self.server.content[&region];
            let newest = Some((stamp, content.table.clone()));
            match state.standing {
                Standing::Asked => {
                    return Err(format!("region {region}: a full frame asked for and not tried"));
                }
                Standing::Out(fault) => {
                    let answered = state.document.map(|id| client.tries[id].answer);
                    expect(fault != Fault::Limit || answered != Some(Answer::Ready), || {
                        format!("region {region}: out by the limit, and its content has answered")
                    })?;
                    expect(shown.iter().all(Option::is_none), || {
                        format!("region {region}: out, and a world holds it")
                    })?;
                }
                Standing::Clear | Standing::Retried => {
                    // None is left without a region it could have, and each ends on the
                    // server's newest document, table and mode.
                    expect(shown[0] == newest && shown[1] == newest, || {
                        format!(
                            "region {region}: the worlds hold {shown:?} and the server's newest \
                             is {newest:?}"
                        )
                    })?;
                    let simulated = client.worlds[PREDICTION].shown[&region].simulated;
                    expect(simulated == content.simulated, || {
                        format!("region {region}: the server's mode is not folded")
                    })?;
                    expect(self.run.ready.contains(&(region, stamp)), || {
                        format!("region {region}: loaded and not acknowledged")
                    })?;
                }
            }
        }
        for &region in self.server.interest.keys() {
            expect(client.regions.contains_key(&region), || {
                format!("region {region}: sent, and the client knows nothing of it")
            })?;
        }
        // No hold outlives what it was taken for: what is live is the tries the regions
        // have.
        let current: BTreeSet<TryId> = client
            .regions
            .values()
            .flat_map(|state| [state.document, state.assets])
            .flatten()
            .collect();
        for (id, tried) in client.tries.iter().enumerate() {
            let live = tried.holds.iter().flatten().any(|&hold| self.run.store.holds[hold].live);
            expect(live == current.contains(&id), || {
                format!(
                    "region {}: try {id} is {} and its holds are {}",
                    tried.region,
                    if current.contains(&id) { "the region's" } else { "over" },
                    if live { "live" } else { "released" }
                )
            })?;
        }
        self.run.end()
    }
}

/// The seeds of a sweep: a fixed count, on a pull request as at night.
const SEEDS: Range<u64> = 0..256;

/// The seeds of `SEEDS` whose session under `rules` and `script` is red, each with what
/// broke first.
fn sweep(rules: Rules, script: Script) -> Vec<(u64, String)> {
    SEEDS
        .filter_map(|seed| {
            Session::new(rules, script, seed).play().err().map(|error| (seed, error))
        })
        .collect()
}

/// A script by hand: a run, and the tick of the last frame pushed.
struct Play {
    run: Run,
    tick: u32,
}

impl Play {
    fn new(rules: Rules) -> Self {
        Self { run: Run::new(rules), tick: 0 }
    }

    /// Pushes a full frame of the changes `regions` makes from its tick, and returns
    /// that tick, which is its documents' stamp.
    fn full_of(
        &mut self,
        regions: impl FnOnce(u32) -> Vec<(Region, Change)>,
    ) -> Result<u32, String> {
        self.tick += 1;
        let mut frame = Frame::full(self.tick);
        frame.regions.extend(regions(self.tick));
        self.run.push(frame)?;
        Ok(self.tick)
    }

    /// Pushes a full frame that names each region with a document of this baseline and
    /// table, and returns its tick, which is the documents' stamp.
    fn full(&mut self, regions: &[(Region, Asset, Option<&[Asset]>)]) -> Result<u32, String> {
        self.full_of(|tick| {
            let document = |&(region, baseline, assets)| (region, relevant(tick, baseline, assets));
            regions.iter().map(document).collect()
        })
    }

    /// As `full`, with the document of region `at` placing `entity`.
    fn full_placing(
        &mut self,
        regions: &[(Region, Asset, Option<&[Asset]>)],
        at: Region,
        entity: Entity,
    ) -> Result<u32, String> {
        self.full_of(|tick| {
            let document = |&(region, baseline, assets)| {
                let change = relevant(tick, baseline, assets);
                (region, if region == at { placing(change, entity) } else { change })
            };
            regions.iter().map(document).collect()
        })
    }

    /// Pushes a frame with one change of one region, made from the frame's tick, and
    /// returns that tick.
    fn delta(&mut self, region: Region, change: impl FnOnce(u32) -> Change) -> Result<u32, String> {
        self.tick += 1;
        self.run.push(Frame::delta(self.tick).with(region, change(self.tick)))?;
        Ok(self.tick)
    }

    /// Pushes `count` frames that say nothing of any region, with no client frame
    /// between them: the replicated world is that many ticks behind.
    fn backlog(&mut self, count: u32) -> Result<(), String> {
        for _ in 0..count {
            self.tick += 1;
            self.run.push(Frame::delta(self.tick))?;
        }
        Ok(())
    }

    /// `count` rounds, each with an empty frame pushed and a client frame.
    fn frames(&mut self, count: u32) -> Result<(), String> {
        for _ in 0..count {
            self.backlog(1)?;
            self.run.frame()?;
        }
        Ok(())
    }
}

// ---- The seeded runs ----

#[test]
fn sound_content_converges_and_asks_for_nothing() {
    for seed in SEEDS {
        let mut session = Session::new(Rules::TABLE, Script::SOUND, seed);
        session.play().unwrap_or_else(|error| panic!("seed {seed}: {error}"));
        assert!(session.run.requests.is_empty(), "seed {seed}: {:?}", session.run.requests);
        assert!(session.run.client.counted.is_empty(), "seed {seed}");
    }
}

#[test]
fn content_that_fails_converges_too() {
    let red = sweep(Rules::TABLE, Script::ROUGH);
    assert!(red.is_empty(), "{} seeds are red, the first: {:?}", red.len(), red.first());
}

#[test]
fn content_whose_entities_roam_converges_too() {
    let red = sweep(Rules::TABLE, Script::ROAMING);
    assert!(red.is_empty(), "{} seeds are red, the first: {:?}", red.len(), red.first());
    // The hold as it stood, whose end let one step of the prediction world pop a full
    // frame and the frames behind it.
    let old = Rules { a_full_frame_steps_alone: false, ..Rules::TABLE };
    let red = sweep(old, Script::ROAMING);
    assert!(red.len() > 8, "{} seeds are red", red.len());
    let other = red.iter().find(|(_, error)| !error.contains("a full frame's own document"));
    assert!(other.is_none(), "red for another reason: {other:?}");
}

// ---- The reviews' sequences ----

/// E1: a region with a count of one is named by the full frame it asked for at one
/// table, and the frame behind it carries the next.
fn a_table_behind_the_retrying_full_frame(rules: Rules) -> Result<(), String> {
    let mut play = Play::new(rules);
    play.run.store.fate(10, 0, 1);
    play.full(&[(7, 1, Some(&[10]))])?;
    play.frames(3)?;
    play.run.expect_standing(7, Standing::Asked)?;
    play.run.expect_requests(&[(7, Reason::AssetFailure)])?;
    let stamp = play.full(&[(7, 1, Some(&[10]))])?;
    play.delta(7, |_| Change::Assets(table(&[10, 11])))?;
    play.frames(5)?;
    play.run.expect_both(7, stamp, Some(&[10, 11]))?;
    play.run.expect_standing(7, Standing::Clear)?;
    play.run.expect_requests(&[(7, Reason::AssetFailure)])?;
    play.run.end()
}

#[test]
fn a_table_behind_the_retrying_full_frame_is_folded() {
    a_table_behind_the_retrying_full_frame(Rules::TABLE).unwrap();
    // The rule as it stood: while the count is one, nothing outside a full frame.
    let old = Rules { alone_ends_at_the_full_frame: false, ..Rules::TABLE };
    let error = a_table_behind_the_retrying_full_frame(old).unwrap_err();
    assert!(error.contains("the script ends on"), "{error}");
    assert!(!sweep(old, Script::ROUGH).is_empty());
}

/// E3: a region out by the limit is named by a full frame, and its content answers
/// while that frame is held for another region.
fn a_region_out_when_a_full_frame_is_pushed(rules: Rules) -> Result<(), String> {
    let mut play = Play::new(rules);
    play.run.store.fate(1, 28, 0);
    play.run.store.fate(2, 8, 0);
    play.full(&[(7, 1, None)])?;
    play.frames(11)?;
    play.run.expect_standing(7, Standing::Asked)?;
    play.run.expect_requests(&[(7, Reason::Divergence)])?;
    play.full(&[(7, 1, None)])?;
    play.frames(11)?;
    play.run.expect_standing(7, Standing::Out(Fault::Limit))?;
    play.run.expect_requests(&[(7, Reason::Divergence)])?;
    // The frame is pushed with the region out, and is held for region 8.
    let held = play.full(&[(7, 1, None), (8, 2, None)])?;
    play.frames(8)?;
    expect(play.run.client.held.is_some(), || "the full frame is held no more".to_owned())?;
    play.run.expect_standing(7, Standing::Asked)?;
    play.run.expect_requests(&[(7, Reason::Divergence), (7, Reason::Divergence)])?;
    play.frames(4)?;
    // Its fold leaves the region out and counts nothing: the next full frame tries it.
    play.run.expect_neither(7)?;
    play.run.expect_both(8, held, None)?;
    play.run.expect_standing(7, Standing::Asked)?;
    expect(play.run.client.counted.len() == 2, || {
        format!("{} failures are counted, and two limits passed", play.run.client.counted.len())
    })?;
    let stamp = play.full(&[(7, 1, None), (8, 2, None)])?;
    play.frames(3)?;
    play.run.expect_both(7, stamp, None)?;
    play.run.expect_standing(7, Standing::Clear)?;
    expect(play.run.store.loads(1) == 1, || "the baseline was read again".to_owned())?;
    play.run.end()
}

#[test]
fn a_full_frame_tries_what_was_not_out_when_it_was_pushed() {
    a_region_out_when_a_full_frame_is_pushed(Rules::TABLE).unwrap();
}

/// E4: a server that leaves every region of `broken` out of every full frame, each with
/// a baseline no load of which ends well. They open one after the other.
fn regions_a_server_keeps_leaving_out(
    rules: Rules,
    broken: &[Region],
) -> (Session, Result<(), String>) {
    let mut session = Session::new(rules, Script::STILL, 0);
    session.server.always = true;
    let mut quiet = Ok(());
    for &region in broken {
        session.run.store.fate(Asset::from(region), 0, u32::MAX);
        session.server.leave_out.insert(region);
        session.server.wanted.insert(region);
        quiet = quiet.and_then(|()| session.rounds(3 * ASK_SPACING));
    }
    quiet = quiet.and_then(|()| session.rounds(6 * ASK_SPACING));
    quiet = quiet.and_then(|()| session.settle());
    (session, quiet)
}

#[test]
fn a_region_left_out_of_every_full_frame_goes_out() {
    let (session, quiet) = regions_a_server_keeps_leaving_out(Rules::TABLE, &[1]);
    quiet.unwrap();
    assert_eq!(session.run.requests, [(1, Reason::AssetFailure)]);
    assert_eq!(session.run.client.standing(1), Standing::Out(Fault::Lookup));
    // The rule as it stood: such a frame clears the count, and the region asks again
    // at every one.
    let old = Rules { unnamed: Unnamed::Clears, ..Rules::TABLE };
    let (session, quiet) = regions_a_server_keeps_leaving_out(old, &[1]);
    let error = quiet.unwrap_err();
    assert!(error.contains("not quiet"), "{error}");
    assert!(session.run.requests.len() > 4, "{:?}", session.run.requests);
}

#[test]
fn two_regions_left_out_do_not_clear_each_other() {
    let (session, quiet) = regions_a_server_keeps_leaving_out(Rules::TABLE, &[1, 2]);
    quiet.unwrap();
    assert_eq!(session.run.requests, [(1, Reason::AssetFailure), (2, Reason::AssetFailure)]);
    assert_eq!(session.run.client.standing(1), Standing::Out(Fault::Lookup));
    assert_eq!(session.run.client.standing(2), Standing::Out(Fault::Lookup));
    // The second review's fix by the letter: a count of one stands and a region that is
    // out is cleared. The full frame one region asks for then clears the other, for
    // ever.
    let letter = Rules { unnamed: Unnamed::OneStays, ..Rules::TABLE };
    let (session, quiet) = regions_a_server_keeps_leaving_out(letter, &[1, 2]);
    let error = quiet.unwrap_err();
    assert!(error.contains("not quiet"), "{error}");
    assert!(session.run.requests.len() > 6, "{:?}", session.run.requests);
}

/// D1: a region both worlds hold is widened twice.
fn a_shown_region_is_widened(rules: Rules) -> Result<(), String> {
    let mut play = Play::new(rules);
    let stamp = play.full(&[(7, 1, Some(&[10]))])?;
    play.frames(3)?;
    play.run.expect_both(7, stamp, Some(&[10]))?;
    play.delta(7, |_| Change::Assets(table(&[11])))?;
    play.frames(4)?;
    play.run.expect_both(7, stamp, Some(&[11]))?;
    // The baseline's hold, the document's table's and the newest table's.
    play.run.expect_holds(7, 3)?;
    play.delta(7, |_| Change::Assets(table(&[12])))?;
    play.frames(4)?;
    play.run.expect_both(7, stamp, Some(&[12]))?;
    play.run.expect_holds(7, 3)?;
    expect(!play.run.store.has(11), || "the table between is held still".to_owned())?;
    play.run.end()
}

#[test]
fn an_assets_change_keeps_the_baseline_held() {
    a_shown_region_is_widened(Rules::TABLE).unwrap();
    // The rule as it stood: an `Assets` is a try, and a newer try ends the one before.
    let old = Rules { assets_keep_the_document: false, ..Rules::TABLE };
    let error = a_shown_region_is_widened(old).unwrap_err();
    assert!(error.contains("the store has let go of version 1"), "{error}");
    let red = sweep(old, Script::SOUND);
    assert!(red.len() > SEEDS.count() / 2, "{} seeds are red", red.len());
}

/// D1, the other half: an `Assets` that fails is never folded, and its hold goes with
/// the region's.
#[test]
fn a_table_never_folded_is_let_go_with_its_region() {
    let mut play = Play::new(Rules::TABLE);
    play.run.store.fate(11, 0, u32::MAX);
    let stamp = play.full(&[(7, 1, Some(&[10]))]).unwrap();
    play.frames(3).unwrap();
    play.delta(7, |_| Change::Assets(table(&[10, 11]))).unwrap();
    play.frames(4).unwrap();
    // A first failure: both worlds keep the region as they hold it.
    play.run.expect_standing(7, Standing::Asked).unwrap();
    play.run.expect_both(7, stamp, Some(&[10])).unwrap();
    play.run.expect_holds(7, 3).unwrap();
    play.full(&[(7, 1, Some(&[10, 11]))]).unwrap();
    play.frames(4).unwrap();
    play.run.expect_standing(7, Standing::Out(Fault::Lookup)).unwrap();
    play.run.expect_neither(7).unwrap();
    play.run.expect_holds(7, 0).unwrap();
    play.run.end().unwrap();
}

/// D1's fix by the letter, "an `Assets` replaces the table's hold": the replicated world
/// has yet to load the document when the `Assets` is pushed.
fn a_region_widened_before_both_worlds_hold_it(rules: Rules) -> Result<(), String> {
    let mut play = Play::new(rules);
    play.full(&[(0, 5, None)])?;
    play.frames(3)?;
    play.backlog(9)?;
    let stamp = play.delta(7, |tick| relevant(tick, 1, Some(&[10])))?;
    play.delta(7, |_| Change::Assets(table(&[11])))?;
    play.frames(8)?;
    play.run.expect_both(7, stamp, Some(&[11]))?;
    play.run.end()
}

#[test]
fn a_documents_own_table_stays_with_its_baseline() {
    a_region_widened_before_both_worlds_hold_it(Rules::TABLE).unwrap();
    let letter = Rules { own_table_with_the_document: false, ..Rules::TABLE };
    let error = a_region_widened_before_both_worlds_hold_it(letter).unwrap_err();
    assert!(error.contains("the store has let go of version 10"), "{error}");
}

/// D2: a widening names a version the client has yet to load.
fn a_widening_that_is_pending(rules: Rules) -> Result<(), String> {
    let mut play = Play::new(rules);
    play.run.store.fate(11, 6, 0);
    let stamp = play.full(&[(7, 1, Some(&[10]))])?;
    play.frames(3)?;
    play.delta(7, |_| Change::Assets(table(&[10, 11])))?;
    play.frames(3)?;
    play.run.expect_both(7, stamp, Some(&[10]))?;
    play.frames(8)?;
    play.run.expect_both(7, stamp, Some(&[10, 11]))?;
    play.run.end()
}

#[test]
fn a_pending_assets_change_is_kept() {
    a_widening_that_is_pending(Rules::TABLE).unwrap();
    let old = Rules { pending_assets_are_kept: false, ..Rules::TABLE };
    let error = a_widening_that_is_pending(old).unwrap_err();
    assert!(error.contains("the script ends on"), "{error}");
}

#[test]
fn a_mode_waits_behind_a_kept_assets_change() {
    let mut play = Play::new(Rules::TABLE);
    play.run.store.fate(11, 6, 0);
    play.full(&[(7, 1, Some(&[10]))]).unwrap();
    play.frames(3).unwrap();
    play.delta(7, |_| Change::Assets(table(&[10, 11]))).unwrap();
    play.delta(7, |_| Change::Mode(false)).unwrap();
    play.frames(3).unwrap();
    assert!(play.run.client.worlds[PREDICTION].shown[&7].simulated);
    play.frames(8).unwrap();
    assert!(!play.run.client.worlds[PREDICTION].shown[&7].simulated);
    assert!(!play.run.client.worlds[REPLICATED].shown[&7].simulated);
    play.run.end().unwrap();
}

/// D3: a region enters, leaves and enters again behind a hold, with another baseline
/// and table the second time.
fn a_region_in_relevance_twice_behind_a_hold(rules: Rules) -> Result<(), String> {
    let mut play = Play::new(rules);
    play.run.store.fate(2, 5, 0);
    play.full(&[(9, 2, None)])?;
    play.delta(7, |tick| relevant(tick, 1, Some(&[10])))?;
    play.delta(7, |_| Change::Irrelevant)?;
    let second = play.delta(7, |tick| relevant(tick, 3, Some(&[20])))?;
    play.frames(4)?;
    expect(play.run.client.held.is_some(), || "the full frame is held no more".to_owned())?;
    // The first document's try is over where the `Irrelevant` is pushed, and its holds
    // go.
    play.run.expect_holds(7, 2)?;
    play.frames(8)?;
    play.run.expect_both(7, second, Some(&[20]))?;
    expect(play.run.client.counted.is_empty(), || "a failure is counted".to_owned())?;
    expect(play.run.ready.contains(&(7, second)), || "not acknowledged".to_owned())?;
    play.run.end()
}

#[test]
fn a_document_is_loaded_from_its_own_try_or_left_out() {
    a_region_in_relevance_twice_behind_a_hold(Rules::TABLE).unwrap();
    let old = Rules { a_try_is_a_documents: false, ..Rules::TABLE };
    let error = a_region_in_relevance_twice_behind_a_hold(old).unwrap_err();
    assert!(error.contains("was loaded from the try of the one stamped"), "{error}");
}

/// D6: a document with no table, and a table that comes later.
#[test]
fn a_document_with_no_table_is_its_baselines_hold_alone() {
    let mut play = Play::new(Rules::TABLE);
    let stamp = play.full(&[(7, 1, None)]).unwrap();
    play.frames(3).unwrap();
    play.run.expect_both(7, stamp, None).unwrap();
    play.run.expect_holds(7, 1).unwrap();
    play.delta(7, |_| Change::Assets(table(&[10]))).unwrap();
    play.frames(4).unwrap();
    play.run.expect_both(7, stamp, Some(&[10])).unwrap();
    play.run.expect_holds(7, 2).unwrap();
    play.run.end().unwrap();
}

/// D7: a full frame names a region both worlds hold, and the new try's task is slow to
/// take its holds.
fn a_new_try_whose_task_is_slow(rules: Rules) -> Result<(), String> {
    let mut play = Play::new(rules);
    play.full(&[(7, 1, None)])?;
    play.frames(3)?;
    play.run.tasks.waits.push_back(8);
    let stamp = play.full(&[(7, 1, None)])?;
    play.frames(3)?;
    // The new try answered from what the old one holds, before its own task returned.
    play.run.expect_both(7, stamp, None)?;
    play.frames(10)?;
    play.run.expect_holds(7, 1)?;
    expect(play.run.store.loads(1) == 1, || "the baseline was read again".to_owned())?;
    play.run.end()
}

#[test]
fn a_release_waits_for_the_newer_holds() {
    a_new_try_whose_task_is_slow(Rules::TABLE).unwrap();
    let old = Rules { release_waits: Waits::Nothing, ..Rules::TABLE };
    let error = a_new_try_whose_task_is_slow(old).unwrap_err();
    assert!(error.contains("the store has let go of version 1"), "{error}");
}

/// What the model found: the try that needs a release to wait is not always one that
/// took the released try's place. Here a region leaves and comes back in one client
/// frame.
fn a_region_that_leaves_and_comes_back(rules: Rules) -> Result<(), String> {
    let mut play = Play::new(rules);
    play.full(&[(7, 1, Some(&[10]))])?;
    play.frames(3)?;
    play.run.tasks.waits.push_back(8);
    play.delta(7, |_| Change::Irrelevant)?;
    let stamp = play.delta(7, |tick| relevant(tick, 1, Some(&[10])))?;
    play.frames(2)?;
    play.run.expect_both(7, stamp, Some(&[10]))?;
    play.frames(12)?;
    play.run.expect_both(7, stamp, Some(&[10]))?;
    expect(play.run.store.loads(1) == 1, || "the baseline was read again".to_owned())?;
    expect(play.run.raced.is_empty(), || "a try raced a release".to_owned())?;
    play.run.end()
}

/// And here a region leaves as another is widened to a version of the first one's
/// table.
fn a_region_that_leaves_as_another_takes_its_version(rules: Rules) -> Result<(), String> {
    let mut play = Play::new(rules);
    let stamp = play.full(&[(7, 1, Some(&[10])), (8, 2, None)])?;
    play.frames(3)?;
    play.run.tasks.waits.push_back(8);
    play.delta(7, |_| Change::Irrelevant)?;
    play.delta(8, |_| Change::Assets(table(&[10])))?;
    play.frames(14)?;
    play.run.expect_neither(7)?;
    play.run.expect_both(8, stamp, Some(&[10]))?;
    expect(play.run.store.loads(10) == 1, || "the shared version was read again".to_owned())?;
    expect(play.run.raced.is_empty(), || "a try raced a release".to_owned())?;
    play.run.end()
}

#[test]
fn a_release_waits_for_every_try_begun() {
    a_region_that_leaves_and_comes_back(Rules::TABLE).unwrap();
    a_region_that_leaves_as_another_takes_its_version(Rules::TABLE).unwrap();
    // D7's fix by the letter: the old task moves into the task of the try that took its
    // place. These tries took nobody's.
    let letter = Rules { release_waits: Waits::Successor, ..Rules::TABLE };
    let error = a_region_that_leaves_and_comes_back(letter).unwrap_err();
    assert!(error.contains("the store has let go of version 1"), "{error}");
    let error = a_region_that_leaves_as_another_takes_its_version(letter).unwrap_err();
    assert!(error.contains("the store has let go of version 10"), "{error}");
    assert!(!sweep(letter, Script::SOUND).is_empty());
}

/// What no rule of the client's covers: a release already spawned, and a region back
/// before it has run. The try answers from what the release is about to let go, and its
/// own hold reads that again.
#[test]
fn a_region_back_while_its_release_is_on_its_way_is_read_twice() {
    let mut play = Play::new(Rules::TABLE);
    play.full(&[(7, 1, None)]).unwrap();
    play.frames(3).unwrap();
    play.run.tasks.waits.extend([3, 6]);
    play.delta(7, |_| Change::Irrelevant).unwrap();
    play.frames(1).unwrap();
    let stamp = play.delta(7, |tick| relevant(tick, 1, None)).unwrap();
    play.frames(1).unwrap();
    play.run.expect_both(7, stamp, None).unwrap();
    play.frames(10).unwrap();
    play.run.expect_both(7, stamp, None).unwrap();
    assert_eq!(play.run.raced.len(), 1);
    assert_eq!(play.run.store.loads(1), 2);
    assert!(play.run.client.counted.is_empty());
    play.run.end().unwrap();
}

/// B1: a load fails once, and the one more try is answered by its own load.
fn a_load_that_fails_once(rules: Rules) -> Result<(), String> {
    let mut play = Play::new(rules);
    play.run.store.fate(1, 0, 1);
    play.full(&[(7, 1, None)])?;
    play.frames(3)?;
    play.run.expect_standing(7, Standing::Asked)?;
    let stamp = play.full(&[(7, 1, None)])?;
    play.frames(4)?;
    play.run.expect_both(7, stamp, None)?;
    play.run.expect_standing(7, Standing::Clear)?;
    play.run.expect_requests(&[(7, Reason::AssetFailure)])?;
    play.run.end()
}

#[test]
fn the_one_more_try_is_answered_by_its_own_load() {
    a_load_that_fails_once(Rules::TABLE).unwrap();
    let old = Rules { a_failure_is_a_holds: false, ..Rules::TABLE };
    let error = a_load_that_fails_once(old).unwrap_err();
    assert!(error.contains("nothing of it failed"), "{error}");
}

/// B6: one world's sync point refuses a document, with the other world behind it or
/// ahead of it.
fn a_refusal_in_one_world(rules: Rules, world: usize) -> Result<(), String> {
    let mut play = Play::new(rules);
    play.full(&[(0, 5, None)])?;
    play.frames(3)?;
    play.backlog(9)?;
    let refused = play.delta(7, |tick| relevant(tick, 1, None))?;
    play.run.oracle.scripted.insert((world, 7, refused));
    play.frames(8)?;
    play.run.expect_neither(7)?;
    play.run.expect_standing(7, Standing::Asked)?;
    play.run.expect_requests(&[(7, Reason::Divergence)])?;
    let stamp = play.full(&[(0, 5, None), (7, 1, None)])?;
    play.frames(3)?;
    play.run.expect_both(7, stamp, None)?;
    play.run.expect_standing(7, Standing::Clear)?;
    play.run.end()
}

#[test]
fn a_refused_document_is_in_neither_world() {
    a_refusal_in_one_world(Rules::TABLE, PREDICTION).unwrap();
    a_refusal_in_one_world(Rules::TABLE, REPLICATED).unwrap();
    // Without the unload a world that loaded the document first keeps it. Here that is
    // the prediction world, which is nine ticks ahead.
    let old = Rules { neither_after_a_failure: false, ..Rules::TABLE };
    let error = a_refusal_in_one_world(old, REPLICATED).unwrap_err();
    assert!(error.contains("one world holds it and the other does not"), "{error}");
}

/// B8, and the corner E4's rule opens: a refusal is a region's first failure, the full
/// frame it asked for leaves the region out, and the region's next `Relevant`, outside
/// a full frame, is refused too. The second refusal is the prediction world's, which it
/// resynced: it asks, and the frame that answers tries nothing of a region that is out.
#[test]
fn a_second_refusal_outside_a_full_frame_puts_a_region_out() {
    let mut play = Play::new(Rules::TABLE);
    play.full(&[(0, 5, None)]).unwrap();
    play.frames(3).unwrap();
    let first = play.delta(7, |tick| relevant(tick, 1, None)).unwrap();
    play.run.oracle.scripted.insert((REPLICATED, 7, first));
    play.frames(4).unwrap();
    play.run.expect_standing(7, Standing::Asked).unwrap();
    play.full(&[(0, 5, None)]).unwrap();
    play.frames(3).unwrap();
    play.run.expect_standing(7, Standing::Retried).unwrap();
    let second = play.delta(7, |tick| relevant(tick, 1, None)).unwrap();
    play.run.oracle.scripted.insert((PREDICTION, 7, second));
    play.frames(4).unwrap();
    play.run.expect_standing(7, Standing::Out(Fault::Refused)).unwrap();
    play.run.expect_neither(7).unwrap();
    let asked = [(7, Reason::Divergence), (7, Reason::Divergence)];
    play.run.expect_requests(&asked).unwrap();
    play.run.expect_holds(7, 0).unwrap();
    play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
    play.frames(3).unwrap();
    play.run.expect_standing(7, Standing::Out(Fault::Refused)).unwrap();
    play.run.expect_neither(7).unwrap();
    play.run.expect_holds(7, 0).unwrap();
    // Out until it leaves: an `Irrelevant` clears it, and it is tried as any region.
    play.delta(7, |_| Change::Irrelevant).unwrap();
    let third = play.delta(7, |tick| relevant(tick, 1, None)).unwrap();
    play.frames(4).unwrap();
    play.run.expect_both(7, third, None).unwrap();
    play.run.expect_standing(7, Standing::Clear).unwrap();
    play.run.expect_requests(&asked).unwrap();
    play.run.end().unwrap();
}

/// A re-join keeps what is out, and its full frame is a full frame as any other.
#[test]
fn a_rejoin_keeps_the_counts() {
    let mut play = Play::new(Rules::TABLE);
    play.run.store.fate(1, 0, u32::MAX);
    play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
    play.frames(3).unwrap();
    play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
    play.frames(3).unwrap();
    play.run.expect_standing(7, Standing::Out(Fault::Lookup)).unwrap();
    play.run.rejoin();
    let stamp = play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
    play.frames(3).unwrap();
    play.run.expect_standing(7, Standing::Out(Fault::Lookup)).unwrap();
    play.run.expect_neither(7).unwrap();
    play.run.expect_both(0, stamp, None).unwrap();
    play.run.expect_requests(&[(7, Reason::AssetFailure)]).unwrap();
    play.run.expect_holds(7, 0).unwrap();
    play.run.end().unwrap();
}

// ---- The third review ----

/// Finding 1: a region's second failure is a refusal by `world`'s sync point, of the
/// document the full frame it asked for carries. Returns what the client asked for,
/// through the frame that answers.
fn a_second_failure_that_is_a_refusal(
    rules: Rules,
    world: usize,
) -> Result<Vec<(Region, Reason)>, String> {
    let mut play = Play::new(rules);
    play.run.store.fate(1, 0, 1);
    play.full(&[(0, 5, None), (7, 1, None)])?;
    play.frames(3)?;
    play.run.expect_standing(7, Standing::Asked)?;
    let retry = play.full(&[(0, 5, None), (7, 1, None)])?;
    play.run.oracle.scripted.insert((world, 7, retry));
    play.frames(3)?;
    play.run.expect_standing(7, Standing::Out(Fault::Refused))?;
    play.run.expect_neither(7)?;
    // The next full frame names a region that is out, and tries nothing of it.
    play.full(&[(0, 5, None), (7, 1, None)])?;
    play.frames(3)?;
    play.run.expect_standing(7, Standing::Out(Fault::Refused))?;
    play.run.expect_holds(7, 0)?;
    play.run.end()?;
    Ok(play.run.requests)
}

#[test]
fn every_resync_of_the_prediction_world_has_its_request() {
    // The prediction world's refusal resynced it: the frame asks, although the region
    // goes out. The replicated world's rolls nothing back and asks for nothing.
    let asked = a_second_failure_that_is_a_refusal(Rules::TABLE, PREDICTION).unwrap();
    assert_eq!(asked, [(7, Reason::AssetFailure), (7, Reason::Divergence)]);
    let asked = a_second_failure_that_is_a_refusal(Rules::TABLE, REPLICATED).unwrap();
    assert_eq!(asked, [(7, Reason::AssetFailure)]);
    // Row 14 as it stood: no second failure asks, and the world the refusal resynced
    // waits for a full frame nobody sends.
    let old = Rules { a_resync_has_its_request: false, ..Rules::TABLE };
    let error = a_second_failure_that_is_a_refusal(old, PREDICTION).unwrap_err();
    assert!(error.contains("the prediction world is resynced and no full frame"), "{error}");
    assert!(!sweep(old, Script::ROUGH).is_empty());
}

/// A server that wants region 1 from its first tick, for a client on which `world`
/// refuses every document of the region. With `left_out` the server leaves the region
/// out of every full frame as well.
fn a_region_a_world_refuses_every_time(world: usize, left_out: bool) -> Session {
    let mut session = Session::new(Rules::TABLE, Script::STILL, 0);
    session.run.oracle.always.insert((world, 1));
    session.server.always = left_out;
    if left_out {
        session.server.leave_out.insert(1);
    }
    session.server.wanted.insert(1);
    session
}

/// The loop that rule brings back, and its bound. It needs two defects at once: the
/// prediction world refuses the region's document every time, and the server leaves the
/// region out of every full frame. Each full frame then gives the region one more try
/// (row 1), each re-entry is refused, resyncs the prediction world and asks.
#[test]
fn a_region_refused_and_left_out_costs_one_full_frame_an_entry() {
    let mut session = a_region_a_world_refuses_every_time(PREDICTION, true);
    let rounds = 12 * ASK_SPACING;
    session.rounds(rounds).unwrap();
    let asked = session.run.requests.clone();
    let entries = session.server.entries[&1];
    assert!(asked.iter().all(|&request| request == (1, Reason::Divergence)), "{asked:?}");
    assert!(asked.len() > 6, "the loop is gone: {asked:?}");
    // One full frame for each re-entry, and one re-entry in `CUT_RETRY` at the most. The
    // server besides cuts one full frame a client asked for in `ASK_SPACING` at the most,
    // which is the longer of the two.
    assert_eq!(u32::try_from(asked.len()).unwrap(), entries);
    assert!(entries <= 1 + rounds / CUT_RETRY, "{entries} entries in {rounds} rounds");
    assert!(entries <= 1 + rounds / ASK_SPACING, "{entries} entries in {rounds} rounds");
    assert_eq!(session.server.fulls, entries);
    session.run.end().unwrap();

    // Either defect alone is quiet. The refusal alone: the full frames name the region,
    // and the one its second failure asked for tries nothing of it.
    let mut session = a_region_a_world_refuses_every_time(PREDICTION, false);
    session.rounds(6 * ASK_SPACING).unwrap();
    session.settle().unwrap();
    assert_eq!(session.run.requests, [(1, Reason::Divergence), (1, Reason::Divergence)]);
    assert_eq!(session.run.client.standing(1), Standing::Out(Fault::Refused));
    // A region left out whose fault resyncs no world: the replicated world's refusal
    // here, and a lookup in `a_region_left_out_of_every_full_frame_goes_out`.
    let mut session = a_region_a_world_refuses_every_time(REPLICATED, true);
    session.rounds(6 * ASK_SPACING).unwrap();
    session.settle().unwrap();
    assert_eq!(session.run.requests, [(1, Reason::Divergence)]);
    assert_eq!(session.run.client.standing(1), Standing::Out(Fault::Refused));
}

/// Finding 2, and the order of `two_documents_that_place_one_entity_are_resynced_once`
/// in `lactose-net-host`'s tests. A full frame places an entity in region 3 and is held
/// for that region's content; behind it region 2 enters with a later document, which
/// places the same entity, moved there meanwhile. Region 3 has one failure counted when
/// the frame is pushed: the frame is the one that failure asked for.
fn two_documents_that_place_one_entity(rules: Rules) -> Result<(), String> {
    let mut play = Play::new(rules);
    play.run.store.fate(1, 6, 1);
    play.full(&[(0, 5, None), (3, 1, None)])?;
    play.frames(9)?;
    play.run.expect_standing(3, Standing::Asked)?;
    let full = play.full_placing(&[(0, 5, None), (3, 1, None)], 3, 9)?;
    play.frames(5)?;
    expect(play.run.client.held.is_some(), || "the full frame is held no more".to_owned())?;
    play.delta(2, |tick| placing(relevant(tick, 2, None), 9))?;
    play.frames(6)?;
    // The full frame's own region is loaded, and its count is cleared.
    play.run.expect_both(3, full, None)?;
    play.run.expect_standing(3, Standing::Clear)?;
    // The later document is the one refused: a first failure, which asks.
    play.run.expect_neither(2)?;
    play.run.expect_standing(2, Standing::Asked)?;
    let asked = [(3, Reason::AssetFailure), (2, Reason::Divergence)];
    play.run.expect_requests(&asked)?;
    // The frame that answers is cut at one stamp, with the entity in region 2 alone.
    let stamp = play.full_placing(&[(0, 5, None), (2, 2, None), (3, 1, None)], 2, 9)?;
    play.frames(3)?;
    play.run.expect_both(2, stamp, None)?;
    play.run.expect_both(3, stamp, None)?;
    play.run.expect_standing(2, Standing::Clear)?;
    play.run.expect_requests(&asked)?;
    play.run.end()
}

#[test]
fn a_full_frame_is_the_last_frame_of_its_step() {
    two_documents_that_place_one_entity(Rules::TABLE).unwrap();
    // The hold as it stood: its end pushed the full frame and the frames behind it into
    // the prediction world's inbox, and one step popped them all. Loads run in ascending
    // region order, so region 2 is loaded first, from the later document, and the full
    // frame's own region 3 is refused: its second failure, with its content sound.
    let old = Rules { a_full_frame_steps_alone: false, ..Rules::TABLE };
    let error = two_documents_that_place_one_entity(old).unwrap_err();
    assert!(error.contains("a full frame's own document is refused"), "{error}");
}

/// What waits behind a full frame the prediction world has yet to pop is dropped by a
/// newer full frame and by a re-join, as what the hold keeps is. The pacer gives the
/// prediction world no step here while the replicated world goes on.
#[test]
fn what_waits_behind_a_full_frame_is_dropped_as_held_frames_are() {
    let mut play = Play::new(Rules::TABLE);
    play.full(&[(0, 5, None)]).unwrap();
    play.frames(3).unwrap();
    play.run.client.steps = 0;
    play.full(&[(0, 5, None)]).unwrap();
    play.frames(1).unwrap();
    let waits = play.delta(7, |tick| relevant(tick, 1, None)).unwrap();
    play.frames(2).unwrap();
    // The replicated world has folded the document, and the prediction world has yet to
    // pop the full frame before it.
    assert_eq!(play.run.shown(REPLICATED, 7), Some((waits, None)));
    assert_eq!(play.run.shown(PREDICTION, 7), None);
    assert!(!play.run.client.worlds[PREDICTION].behind.is_empty());
    let second = play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
    assert!(play.run.client.worlds[PREDICTION].behind.is_empty());
    play.run.client.steps = 1;
    play.frames(3).unwrap();
    play.run.expect_both(7, second, None).unwrap();
    let folded = |play: &Play, name: u32| {
        play.run
            .client
            .loaded
            .iter()
            .any(|loaded| loaded.world == PREDICTION && loaded.name == name)
    };
    assert!(!folded(&play, waits), "the prediction world folded a frame a full frame replaced");

    // A re-join: the old session's frames are gone from the hold, from both inboxes and
    // from behind the full frame.
    play.run.client.steps = 0;
    play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
    play.frames(1).unwrap();
    play.delta(7, |_| Change::Irrelevant).unwrap();
    assert!(!play.run.client.worlds[PREDICTION].behind.is_empty());
    play.run.rejoin();
    assert!(play.run.client.worlds.iter().all(|world| world.inbox.len() + world.behind.len() == 0));
    play.run.client.steps = 1;
    let join = play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
    play.frames(3).unwrap();
    play.run.expect_both(7, join, None).unwrap();
    play.run.end().unwrap();
}

/// Finding 3, row 1, `Out`: a full frame that does not name a region gives a region that
/// is out one more try, whose failure asks for nothing.
#[test]
fn a_full_frame_that_leaves_a_region_out_gives_it_one_more_try() {
    let mut play = Play::new(Rules::TABLE);
    play.run.store.fate(1, 0, 3);
    for _ in 0..2 {
        play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
        play.frames(3).unwrap();
    }
    play.run.expect_standing(7, Standing::Out(Fault::Lookup)).unwrap();
    play.full(&[(0, 5, None)]).unwrap();
    play.frames(3).unwrap();
    play.run.expect_standing(7, Standing::Retried).unwrap();
    play.delta(7, |tick| relevant(tick, 1, None)).unwrap();
    play.frames(3).unwrap();
    play.run.expect_standing(7, Standing::Out(Fault::Lookup)).unwrap();
    play.run.expect_requests(&[(7, Reason::AssetFailure)]).unwrap();
    // The content is mended: the next such frame lets the region back.
    play.full(&[(0, 5, None)]).unwrap();
    let stamp = play.delta(7, |tick| relevant(tick, 1, None)).unwrap();
    play.frames(4).unwrap();
    play.run.expect_both(7, stamp, None).unwrap();
    play.run.expect_standing(7, Standing::Clear).unwrap();
    play.run.end().unwrap();
}

/// Finding 3, row 6: an `Irrelevant` clears the count, so the next failure is a first
/// one and asks.
#[test]
fn an_irrelevant_clears_the_count() {
    let mut play = Play::new(Rules::TABLE);
    play.run.store.fate(1, 0, u32::MAX);
    play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
    play.frames(3).unwrap();
    play.run.expect_standing(7, Standing::Asked).unwrap();
    play.delta(7, |_| Change::Irrelevant).unwrap();
    play.run.expect_standing(7, Standing::Clear).unwrap();
    play.delta(7, |tick| relevant(tick, 1, None)).unwrap();
    play.frames(3).unwrap();
    play.run.expect_standing(7, Standing::Asked).unwrap();
    play.run.expect_requests(&[(7, Reason::AssetFailure), (7, Reason::AssetFailure)]).unwrap();
    // The count of a region that has its one more try is cleared as well: the failure
    // after it is a first one, where the region would have gone out.
    play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
    play.run.expect_standing(7, Standing::Retried).unwrap();
    play.delta(7, |_| Change::Irrelevant).unwrap();
    play.run.expect_standing(7, Standing::Clear).unwrap();
    play.delta(7, |tick| relevant(tick, 1, None)).unwrap();
    play.frames(4).unwrap();
    play.run.expect_standing(7, Standing::Asked).unwrap();
    play.run.expect_requests(&[(7, Reason::AssetFailure); 3]).unwrap();
    play.run.end().unwrap();
}

/// Finding 3, rows 8 and 9, `Out` by the limit: the hold does not wait for the region,
/// and a load that fails after all ends its tries.
#[test]
fn a_region_out_by_the_limit_holds_no_frame_back_and_lets_go_at_a_failure() {
    let mut play = Play::new(Rules::TABLE);
    play.run.store.fate(1, 40, u32::MAX);
    for _ in 0..2 {
        play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
        play.frames(11).unwrap();
    }
    play.run.expect_standing(7, Standing::Out(Fault::Limit)).unwrap();
    let stamp = play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
    play.frames(2).unwrap();
    assert!(play.run.client.held.is_none(), "held for a region that is out");
    play.run.expect_both(0, stamp, None).unwrap();
    play.frames(40).unwrap();
    play.run.expect_standing(7, Standing::Out(Fault::Limit)).unwrap();
    play.run.expect_holds(7, 0).unwrap();
    play.run.expect_requests(&[(7, Reason::Divergence)]).unwrap();
    play.run.end().unwrap();
}

/// Row 16: a re-join drops what each world keeps. A document of the old session whose
/// content answers after the re-join is loaded by no world and acknowledged to nobody;
/// its try stands until the join's full frame is read.
#[test]
fn a_rejoin_drops_what_a_world_keeps() {
    let mut play = Play::new(Rules::TABLE);
    play.run.store.fate(1, 6, 0);
    play.full(&[(0, 5, None)]).unwrap();
    play.frames(3).unwrap();
    let old = play.delta(7, |tick| relevant(tick, 1, None)).unwrap();
    play.frames(2).unwrap();
    assert!(play.run.client.worlds.iter().all(|world| world.kept.contains_key(&7)));
    play.run.rejoin();
    // The old session's frames are gone, and the new one's full frame has yet to come.
    for _ in 0..10 {
        play.run.frame().unwrap();
    }
    assert!(play.run.store.has(1), "the content has not answered");
    assert_eq!(play.run.shown(PREDICTION, 7), None);
    assert_eq!(play.run.shown(REPLICATED, 7), None);
    play.run.expect_holds(7, 1).unwrap();
    let join = play.full(&[(0, 5, None), (7, 1, None)]).unwrap();
    play.frames(3).unwrap();
    play.run.expect_both(7, join, None).unwrap();
    assert!(!play.run.ready.contains(&(7, old)), "an old session's document is acknowledged");
    assert!(play.run.ready.contains(&(7, join)));
    play.run.end().unwrap();
}

/// Row 15: a document is acknowledged once, in the frame that first finds both worlds
/// holding its region from it, and not again for whatever is folded over it.
#[test]
fn a_document_is_acknowledged_once() {
    let mut play = Play::new(Rules::TABLE);
    let first = play.full(&[(7, 1, Some(&[10]))]).unwrap();
    play.frames(3).unwrap();
    assert_eq!(play.run.ready, [(7, first)]);
    play.delta(7, |_| Change::Assets(table(&[11]))).unwrap();
    play.delta(7, |_| Change::Mode(false)).unwrap();
    play.frames(6).unwrap();
    play.run.expect_both(7, first, Some(&[11])).unwrap();
    assert_eq!(play.run.ready, [(7, first)]);
    // A newer document of the region is another try, acknowledged in its turn.
    let second = play.full(&[(7, 1, Some(&[11]))]).unwrap();
    play.frames(4).unwrap();
    play.run.expect_both(7, second, Some(&[11])).unwrap();
    assert_eq!(play.run.ready, [(7, first), (7, second)]);
    play.run.end().unwrap();
}

/// Rows 11 and 14: a document no bundle can be built from is a `Bundle` fault, which
/// asks with `Divergence` at a region's first failure and for nothing at its second.
#[test]
fn a_bundle_that_cannot_be_built_asks_with_divergence() {
    let mut play = Play::new(Rules::TABLE);
    play.full(&[(0, 5, None)]).unwrap();
    play.frames(3).unwrap();
    play.delta(7, |tick| unsound(relevant(tick, 1, None))).unwrap();
    play.frames(3).unwrap();
    play.run.expect_standing(7, Standing::Asked).unwrap();
    play.run.expect_neither(7).unwrap();
    play.run.expect_requests(&[(7, Reason::Divergence)]).unwrap();
    // A first failure leaves the tries standing.
    play.run.expect_holds(7, 1).unwrap();
    let both = |tick| vec![(0, relevant(tick, 5, None)), (7, unsound(relevant(tick, 1, None)))];
    play.full_of(both).unwrap();
    play.frames(3).unwrap();
    play.run.expect_standing(7, Standing::Out(Fault::Bundle)).unwrap();
    play.run.expect_requests(&[(7, Reason::Divergence)]).unwrap();
    play.run.expect_holds(7, 0).unwrap();
    play.run.end().unwrap();
}
