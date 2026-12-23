//! One walk: the pack mounted in a store of its own, the client's world and render side over it
//! on `lactose-rhi-null`, the player's join and the borders crossed, each step timed.
//!
//! No system is added: the player's row is moved between two steps ([`move_player`]).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::{Duration, Instant};

use lactose_app::{
    CookedWorld, Draw, FrameCounts, FrameTime, PresentSide, Region, RegionScene, RenderSide, Shown,
    Start, Submitted, TICK_PERIOD, build_shown,
};
use lactose_app_client::{
    ClientRender, FIXED_FRACTION, FIXED_SAMPLE, Frames, Play, WALK_JOIN, client_loaders,
};
use lactose_asset::Store;
use lactose_asset_api::{AssetCatalog, AssetResidency, LoadPriority, Readiness, UntypedHandle};
use lactose_bundle::RegionLayout;
use lactose_core::Result;
use lactose_ecs::RegionId;
use lactose_input_host::LatestSample;
use lactose_io::{File, Io};
use lactose_platform::{PresentThread, present_thread};
use lactose_present_api::{InstanceSink, PresentFrame};
use lactose_renderer::RegionStatus;
use lactose_rhi_api::{Extent, QueuePath};
use lactose_scene_gen::Field;
use lactose_sim::RegionControl;
use lactose_task::{Executor, JobContext};

use crate::support::field::{At, Expected, Unshown, generous, move_player};
use crate::support::{SCENE_LEAST, bounded, lock, null_device, null_shaders};

/// The frame of every walk: the client's own target at 2560 by 1440.
const EXTENT: Extent = Extent { width: 2560, height: 1440 };

/// The cell whose region is pinned, and the cell the player joins.
const PINNED: At = (0, 0);
const JOIN: At = (-2, -2);

/// The longest a stage's regions are waited for.
const PATIENCE: Duration = Duration::from_secs(30);

/// The bytes the other caller reads, and those it replaces a file with.
pub const SMALL: u64 = 4096;
const REPLACED: usize = 1 << 20;

/// A step of the world and its frame, from [`Shown::step`]'s call to its return.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Frame {
    pub start: Instant,
    pub end: Instant,
    /// Whether a region the world should have held was not drawn when it began.
    pub load: bool,
}

impl Frame {
    pub fn time(&self) -> Duration {
        self.end - self.start
    }
}

/// The join or a border: the regions asked for, and the frames to the next one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stage {
    /// The border's `move_to_region`; the call of the step whose input holds the join.
    pub asked: Instant,
    /// The return of the first step after which every region expected was drawn.
    pub drawn: Instant,
    /// The return of the first step after which the driver had them all in its frames.
    pub entered: Instant,
    /// The frames it was not drawn within, past the dwell every stage has.
    pub over: u32,
}

/// The two requests of another caller of the same pool, each from their one submit to its
/// answer: a small read of a file of its own, and a file replaced.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Answered {
    pub read: Duration,
    pub replace: Duration,
}

impl Answered {
    pub fn worst(&self) -> Duration {
        self.read.max(self.replace)
    }
}

/// Whether every region of `expected` is on the scene with nothing of its arrival still to
/// come: drawn whole, as the renderer says after a submit.
pub fn drawn(expected: &Expected, regions: &BTreeMap<RegionId, RegionStatus>) -> bool {
    let whole = |region| regions.get(region).is_some_and(|status| status.pending == 0);
    expected.loaded.iter().all(whole)
}

/// The client's render side, its regions read after each submit.
struct Noted {
    inner: ClientRender,
    regions: Arc<Mutex<BTreeMap<RegionId, RegionStatus>>>,
}

impl RegionScene for Noted {
    fn admit(&mut self, region: RegionId, assets: &[UntypedHandle]) -> Result<u64> {
        self.inner.admit(region, assets)
    }

    fn release(&mut self, region: RegionId) -> Result<()> {
        self.inner.release(region)
    }

    fn epoch(&self) -> u64 {
        self.inner.epoch()
    }
}

impl RenderSide for Noted {
    fn present_queue(&self) -> QueuePath {
        self.inner.present_queue()
    }

    fn open(&mut self, ctx: &mut JobContext<'_>) -> Result<Region> {
        self.inner.open(ctx)
    }

    fn sink(&mut self) -> Box<dyn InstanceSink> {
        self.inner.sink()
    }

    fn present(
        &mut self,
        ctx: &mut JobContext<'_>,
        frame: &PresentFrame<'_>,
        time: FrameTime,
    ) -> Result<()> {
        self.inner.present(ctx, frame, time)
    }

    fn draw(&mut self, ctx: &mut JobContext<'_>, draw: Draw) -> Result<FrameCounts> {
        self.inner.draw(ctx, draw)
    }

    fn submit(&mut self) -> Result<Submitted> {
        let submitted = self.inner.submit()?;
        let mut regions = lock(&self.regions);
        regions.clear();
        regions.extend(self.inner.renderer().regions());
        Ok(submitted)
    }
}

/// A world that streams `field-500k` from one pack through `io`, stepped at the tick's pace on
/// the thread that made it, with the pinned region alone in it until the join.
pub struct Walk {
    executor: Executor,
    io: Io,
    store: Arc<Store>,
    shown: Option<Shown>,
    present: Option<PresentThread<Box<dyn PresentSide>>>,
    input: Arc<LatestSample>,
    frames: Frames,
    regions: Arc<Mutex<BTreeMap<RegionId, RegionStatus>>>,
    expected: Expected,
    at: At,
    begun: Instant,
    steps: u32,
    dwell: u32,
}

impl Walk {
    /// Builds the world over `pack` and steps it until the pinned region is drawn; each stage
    /// then dwells `dwell` frames.
    pub fn new(executor: &Executor, io: Io, pack: PathBuf, dwell: u32) -> Self {
        let store =
            Arc::new(Store::new(executor.clone(), io.clone(), client_loaders()).expect("a store"));
        executor.block_on(store.mount(pack)).expect("the pack mounts");
        store.request_newest(RegionLayout::ID, LoadPriority(u8::MAX));
        executor.block_on(store.settled());
        let Readiness::Ready(layout) = store.newest(RegionLayout::ID) else {
            panic!("the pack publishes the layout");
        };
        let layout = layout.downcast::<RegionLayout>().expect("the layout's kind");
        let cells = layout.entries().iter();
        let cells = cells.map(|entry| (RegionId(entry.region), (entry.x, entry.y))).collect();
        let expected = Expected::new(cells, RegionId(0));
        let (pinned, join) = (expected.region(PINNED), expected.region(JOIN));
        let expected = Expected::new(expected.cells, pinned);

        let cooked = CookedWorld { store: Arc::clone(&store) as Arc<dyn AssetResidency>, layout };
        let mut play = Play::over_packs(cooked, join).expect("a world over the pack");
        let RegionControl::Anchored { pinned: held, .. } = &mut play.world.regions else {
            panic!("a world over packs is anchored");
        };
        held.insert(pinned);
        play.frames = Frames::held(join);

        let (device, _, _) = null_device(SCENE_LEAST);
        let input = Arc::new(LatestSample::new());
        let scene = generous(&Field::field_500k());
        let inner =
            ClientRender::with_scene(&device, &null_shaders(), &scene, Arc::clone(&input), None)
                .expect("the client's render side");
        let regions = Arc::new(Mutex::new(BTreeMap::new()));
        let render = Noted { inner, regions: Arc::clone(&regions) };
        let platform = Arc::clone(executor.platform());
        let (lane, present) = present_thread(&*platform, Box::new(Unshown) as Box<dyn PresentSide>)
            .expect("the present thread");
        let Play { game, world, cooked, frames } = play;
        let shown =
            build_shown(executor, game, world, Start::Fresh, cooked, Box::new(render), lane)
                .expect("the shown world");
        let mut walk = Self {
            executor: executor.clone(),
            io,
            store,
            shown: Some(shown),
            present: Some(present),
            input,
            frames,
            regions,
            expected,
            at: JOIN,
            begun: Instant::now(),
            steps: 0,
            dwell,
        };
        while !walk.drawn() {
            assert!(walk.begun.elapsed() < PATIENCE, "the pinned region is not drawn");
            walk.step();
        }
        walk
    }

    fn shown(&self) -> &Shown {
        self.shown.as_ref().expect("a world")
    }

    fn drawn(&self) -> bool {
        drawn(&self.expected, &lock(&self.regions))
    }

    /// One step and its frame, a tick after the last, with no failure and no refusal in it;
    /// from its call to its return.
    fn step(&mut self) -> (Instant, Instant) {
        let now = self.begun + TICK_PERIOD * self.steps;
        std::thread::sleep(now.saturating_duration_since(Instant::now()));
        self.input.publish(FIXED_SAMPLE);
        let shown = self.shown.take().expect("a world");
        let input = self.frames.next(shown.server().tick());
        let time = FrameTime { now, fraction: FIXED_FRACTION };
        // Timed inside the bounded future: not the bound's keeping thread, which `bounded`
        // starts before and joins after.
        let step = async {
            let start = Instant::now();
            let stepped = shown.step(&self.executor, input, time, Some(EXTENT)).await;
            (stepped, (start, Instant::now()))
        };
        let (stepped, span) = bounded(&self.executor, step, "a step");
        let (next, output, _) = stepped.expect("the step");
        assert!(output.failures.is_empty(), "{:?}", output.failures);
        assert!(output.refusals.is_empty(), "{:?}", output.refusals);
        self.shown = Some(next);
        self.steps += 1;
        span
    }

    /// The player joins, with `beside` called as the step that holds the join begins.
    pub fn join(&mut self, frames: &mut Vec<Frame>, beside: impl FnOnce()) -> Stage {
        while !self.shown().server().tick().0.is_multiple_of(WALK_JOIN) {
            self.step();
        }
        assert!(self.frames.settled(self.shown().server().tick()), "a tick a join may be in");
        self.expected.stand(self.at);
        beside();
        self.stage(None, frames)
    }

    /// The player crosses into the region at `to`, a cell away.
    pub fn cross(&mut self, to: At, frames: &mut Vec<Frame>) -> Stage {
        let (from, into) = (self.expected.region(self.at), self.expected.region(to));
        self.at = to;
        self.expected.stand(to);
        let world = self.shown.as_mut().expect("a world").server_mut().simulation_mut().world_mut();
        let asked = Instant::now();
        move_player(world, from, into);
        self.stage(Some(asked), frames)
    }

    /// Steps the dwell, and on past it until every region expected is drawn. `asked` is the
    /// first step's call where it is not given.
    fn stage(&mut self, asked: Option<Instant>, frames: &mut Vec<Frame>) -> Stage {
        let (mut from, mut entered, mut drawn, mut stepped) = (asked, None, None, 0);
        while stepped < self.dwell || drawn.is_none() {
            let (start, end) = self.step();
            stepped += 1;
            frames.push(Frame { start, end, load: drawn.is_none() });
            let asked = *from.get_or_insert(start);
            assert!(end - asked < PATIENCE, "{:?} drawn", lock(&self.regions).keys());
            if self.shown().server().stream().entered == self.expected.admissions {
                entered.get_or_insert(end);
            }
            if self.drawn() {
                drawn.get_or_insert((end, stepped));
            }
        }
        let (drawn, at) = drawn.expect("the loop's end");
        let entered = entered.expect("the driver put every region drawn into a frame");
        let over = at.saturating_sub(self.dwell);
        Stage { asked: from.expect("a step"), drawn, entered, over }
    }

    /// Stops the world, the store and the pool, the regions the driver loaded being those the
    /// test's own model counts.
    pub fn stop(mut self) {
        assert_eq!(self.shown().server().stream().entered, self.expected.admissions);
        let shown = self.shown.take().expect("a world");
        let stopped = bounded(&self.executor, shown.stop(), "the stop").expect("stopped");
        let present = self.present.take().expect("the present thread");
        drop(bounded(&self.executor, present.stop(), "the present thread's stop"));
        drop((stopped, self.store));
        self.io.shutdown();
    }
}

/// Another caller's two requests, submitted together from the calling thread and each timed to
/// its answer.
pub fn ask(executor: &Executor, io: &Io, file: &File, replaced: PathBuf) -> Answered {
    let bytes = vec![0xA5; REPLACED];
    let asked = Instant::now();
    executor.block_on(async {
        let mut read = pin!(file.read_at(0, SMALL));
        let mut replace = pin!(io.replace(replaced, bytes));
        let (mut read_after, mut replaced_after) = (None, None);
        std::future::poll_fn(|cx| {
            if read_after.is_none()
                && let Poll::Ready(read) = read.as_mut().poll(cx)
            {
                read.expect("the small read");
                read_after = Some(asked.elapsed());
            }
            if replaced_after.is_none()
                && let Poll::Ready(replaced) = replace.as_mut().poll(cx)
            {
                replaced.expect("the replace");
                replaced_after = Some(asked.elapsed());
            }
            match (read_after, replaced_after) {
                (Some(read), Some(replace)) => Poll::Ready(Answered { read, replace }),
                _ => Poll::Pending,
            }
        })
        .await
    })
}

#[test]
fn a_region_with_bytes_of_its_arrival_to_copy_is_not_drawn() {
    let [here, there] = [1, 2].map(RegionId);
    let cells = BTreeMap::from([(here, (0, 0)), (there, (9, 9))]);
    let expected = Expected::new(cells, here);
    let on_the_scene =
        |region, pending| BTreeMap::from([(region, RegionStatus { block: None, pending })]);
    assert!(!drawn(&expected, &BTreeMap::new()));
    assert!(!drawn(&expected, &on_the_scene(there, 0)));
    assert!(!drawn(&expected, &on_the_scene(here, 1)), "entered, and not whole");
    assert!(drawn(&expected, &on_the_scene(here, 0)));
}
