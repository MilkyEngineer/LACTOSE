//! README, "Streaming", *What the wait checks*, driven as `Headless::step` drives a step
//! (C27): `Server::step` under `Executor::block_on` on the test's own thread, over a server
//! that `build_server` made on the store of this file's content. The store's budgets are
//! set once, before the server is built, and never changed (C16). Each check is an `error`
//! log, a counter of `StreamStats` and a `debug_assert!`. A test build has debug
//! assertions, so the step that counts panics, and the panic unwinds to the test. The log
//! is caught on the test's own thread, where the wait runs.

use std::panic::{AssertUnwindSafe, catch_unwind};

use lactose_app::{Game, LOG_TARGET, Server, Start, StreamStats, WorldConfig, build_server};
use lactose_sim::{RegionAtlas, RegionControl};

use super::*;

static EMPTY: Game = Game { name: "checks", crates: &[], order: None, sessions: None };

/// The `error` events logged under the crate's target on the thread it is the default of.
#[derive(Clone, Default)]
struct Errors(Arc<Mutex<Vec<String>>>);

impl Errors {
    /// The errors whose message contains `text`.
    fn naming(&self, text: &str) -> usize {
        let errors = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        errors.iter().filter(|message| message.contains(text)).count()
    }

    fn count(&self) -> usize {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).len()
    }
}

/// An event's fields as text.
struct Message(String);

impl tracing::field::Visit for Message {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        use std::fmt::Write as _;
        let _ = write!(self.0, "{}={value:?} ", field.name());
    }
}

impl tracing::Subscriber for Errors {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target() == LOG_TARGET && *metadata.level() == tracing::Level::ERROR
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut message = Message(String::new());
        event.record(&mut message);
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(message.0);
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// The second precondition's log.
const MEMORY: &str = "memory budget must refuse nothing";
/// The first precondition's log.
const UNASKED: &str = "took a later table nobody asked for";

/// Budgets whose memory budget is `resident_bytes`.
fn budget(resident_bytes: u64) -> Budgets {
    Budgets { memory: MemoryBudget { resident_bytes }, ..Budgets::UNBOUNDED }
}

/// An `Anchored` server over `content` with `A` pinned, at `pace`; the store's budgets
/// are `budgets` from before the server is built.
fn server_over(
    content: &Content,
    executor: &Executor,
    pace: StreamPace,
    budgets: Budgets,
) -> Server {
    content.store.set_budgets(budgets);
    let mut config = WorldConfig::headless();
    config.stream.pace = pace;
    let atlas = RegionAtlas::from_layout(&content.cooked.layout).unwrap();
    config.regions = RegionControl::Anchored { atlas, pinned: BTreeSet::from([A]) };
    build_server(executor, &EMPTY, config, Start::Fresh, content.cooked.clone()).unwrap()
}

/// One step on the test's thread, `errors` its subscriber: the server, or `None` where
/// the step's debug assertion panicked.
fn step(executor: &Executor, server: Server, errors: &Errors) -> Option<Server> {
    tracing::subscriber::with_default(errors.clone(), || {
        let stepping = || {
            let stepped = executor.block_on(server.step(executor, TickInput::default()));
            stepped.map(|(server, _)| server).map_err(Box::new)
        };
        // A step that fails is a failure of the test, not the check's panic.
        catch_unwind(AssertUnwindSafe(stepping)).ok().map(|stepped| stepped.expect("the step"))
    })
}

/// Steps that must not panic, until `done` holds of the server.
fn step_until(
    executor: &Executor,
    mut server: Server,
    errors: &Errors,
    done: impl Fn(&Server) -> bool,
) -> Server {
    for _ in 0..5_000 {
        if done(&server) {
            return server;
        }
        server = step(executor, server, errors).expect("no check fires");
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("the condition never held");
}

/// Steps until a check fires: the step that panics, under debug assertions, and
/// otherwise the first after which `counted` reads above zero. Returns that count, or
/// `None` for the panic.
fn until_checked(
    executor: &Executor,
    mut server: Server,
    errors: &Errors,
    counted: fn(&StreamStats) -> u64,
) -> Option<u64> {
    for _ in 0..5_000 {
        let next = step(executor, server, errors)?;
        let count = counted(&next.stream());
        if count > 0 {
            next.shutdown();
            return Some(count);
        }
        server = next;
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("no check fired");
}

/// The check fired as *What the wait checks* states: one log naming its precondition,
/// then the panic, or, without debug assertions, the counter.
fn assert_checked(fired: Option<u64>, errors: &Errors, precondition: &str) {
    assert_eq!(errors.naming(precondition), 1, "one log");
    assert_eq!(errors.count(), 1, "and no other");
    if cfg!(debug_assertions) {
        assert_eq!(fired, None, "the debug assertion panics");
    } else {
        assert!(fired.is_some_and(|count| count >= 1));
    }
}

fn loaded(server: &Server) -> bool {
    server.simulation().world().regions().any(|region| region == A)
}

/// The version of the shared asset in `A`'s table in the world.
fn shared_in_world(server: &Server) -> Option<AssetVersion> {
    let world = server.simulation().world();
    world.region_assets(A).and_then(|pinned| pinned.table().get(shared()))
}

/// The second precondition broken: a store whose memory budget refuses a load. The
/// step whose wait reads the refusal logs it, naming the precondition, and panics.
#[test]
fn a_lockstep_wait_that_reads_a_memory_refusal_logs_counts_and_asserts() {
    let content = content(&[A]);
    let executor = executor();
    let errors = Errors::default();
    let server = server_over(&content, &executor, StreamPace::Lockstep, budget(0));
    let fired = until_checked(&executor, server, &errors, |stats| stats.lockstep_memory_refusals);
    assert_checked(fired, &errors, MEMORY);
    assert!(content.store.stats().refused_resident >= 1);
}

/// The first precondition broken: a mount publishes a new version of an asset a loaded
/// region's set names. The step that takes the later table logs it and panics.
#[test]
fn a_lockstep_wait_that_takes_a_later_table_nobody_asked_for_logs_counts_and_asserts() {
    let content = content(&[A]);
    let executor = executor();
    let errors = Errors::default();
    let server = server_over(&content, &executor, StreamPace::Lockstep, Budgets::UNBOUNDED);
    let server = step_until(&executor, server, &errors, loaded);
    assert!(shared_in_world(&server).is_some(), "A's table names the shared asset");
    content.publish_shared_again();
    let fired = until_checked(&executor, server, &errors, |stats| stats.lockstep_unasked_tables);
    assert_checked(fired, &errors, UNASKED);
}

/// C22 of the third concurrency review: the shared asset made current by a request, a
/// mount that renames it, and only then the session's first hold, which reads the older
/// version while the newer loads and then the newer: one table nobody asked for.
#[test]
fn a_mount_between_a_request_and_the_first_hold_counts_the_holds_later_table() {
    let content = content(&[A]);
    let executor = executor();
    let errors = Errors::default();
    for id in [shared(), asset_of(A)] {
        content.store.request_newest(id, LoadPriority(255));
    }
    executor.block_on(content.store.settled());
    let Readiness::Ready(older) = content.store.newest(shared()) else { panic!("current") };
    let closed = content.loads.close();
    content.publish_shared_again();
    let server = server_over(&content, &executor, StreamPace::Lockstep, Budgets::UNBOUNDED);
    let server = step_until(&executor, server, &errors, loaded);
    assert_eq!(shared_in_world(&server), Some(older.version()), "the older, while the newer loads");
    assert_eq!(server.stream().lockstep_unasked_tables, 0);
    drop(closed);
    let fired = until_checked(&executor, server, &errors, |stats| stats.lockstep_unasked_tables);
    assert_checked(fired, &errors, UNASKED);
}

/// Under `Free` neither precondition is read or counted: a memory refusal and a moved
/// index leave both counters at zero and log nothing.
#[test]
fn a_free_session_counts_neither_check() {
    let executor = executor();
    let errors = Errors::default();

    let refusing = content(&[A]);
    let server = server_over(&refusing, &executor, StreamPace::Free, budget(0));
    let server =
        step_until(&executor, server, &errors, |_| refusing.store.stats().refused_resident >= 1);
    let server = step(&executor, server, &errors).expect("no check");
    assert_eq!(server.stream().lockstep_memory_refusals, 0);
    server.shutdown();

    let moving = content(&[A]);
    let server = server_over(&moving, &executor, StreamPace::Free, Budgets::UNBOUNDED);
    let server = step_until(&executor, server, &errors, |server| shared_in_world(server).is_some());
    let before = shared_in_world(&server);
    moving.publish_shared_again();
    let server = step_until(&executor, server, &errors, |server| shared_in_world(server) != before);
    assert_eq!(server.stream().lockstep_unasked_tables, 0);
    assert_eq!(errors.count(), 0);
    server.shutdown();
}

/// The driver's counter, for a region being widened: the region's own later table counts
/// one whether or not a widening is in flight, and a widening's table counts nothing.
#[test]
fn a_widenings_table_counts_nothing_and_a_widened_regions_own_later_table_counts_one() {
    let content = content(&[A]);
    let executor = executor();
    let mut driver =
        driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Lockstep);
    driver.request(A, near(1));
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);
    accept(&mut driver, &input);

    // A widening's table.
    driver.widen(ResidentAssets {
        tick: Tick(1),
        region: A,
        assets: AssetSet::from_iter([stray()]),
    });
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);
    assert!(input.assets[&A].table().get(stray()).is_some(), "the wider table entered");
    assert_eq!(driver.stats().lockstep_unasked_tables, 0, "a widening's table");

    // A widening in flight, its looks held back, when the index moves.
    content.gate.close(missing(A));
    let assets = AssetSet::from_iter([missing(A)]);
    driver.widen(ResidentAssets { tick: Tick(2), region: A, assets });
    content.publish_shared_again();
    let mut input = TickInput::default();
    let moved = |input: &TickInput| input.assets.get(&A).and_then(|p| p.table().get(shared()));
    for _ in 0..5_000 {
        if driver.stats().lockstep_unasked_tables > 0 {
            break;
        }
        driver.poll(&mut input).unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(moved(&input).is_some(), "the region's own later table");
    assert_eq!(driver.stats().lockstep_unasked_tables, 1, "while it is being widened");
    content.gate.open(missing(A));
}
