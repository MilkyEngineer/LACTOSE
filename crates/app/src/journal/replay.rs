//! The replay driver: a server's world built from a journal's header, its checkpoint
//! restored, and its frames stepped against the hashes they hold.
//!
//! The recorder read a store as it streamed; the driver asks its own store for what each
//! frame names, by exact version, and waits. Nothing here decides what loads, so nothing
//! here can differ from the recording but the build, which the header's check rules out.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_asset::RegionBaseline;
use lactose_asset_api::{
    AssetId, AssetKind, AssetResidency, AssetVersion, ErasedLoader, LoadPriority, PinnedTable,
    Readiness, UntypedHandle, VersionTable,
};
use lactose_bundle::{Baseline, RegionLayout};
use lactose_core::{Error, ErrorKind, Result, Tick};
use lactose_ecs::{RegionConfig, RegionId, WorldKind};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{PhysicsConfig, SNAPSHOT_NAME};
use lactose_sim::journal::{
    Checkpoint, Journal, JournalFrame, JournalHeader, JournalLoad, service_key,
};
use lactose_sim::{RegionAtlas, RegionBundle, RegionControl, Simulation, TickInput};
use lactose_task::{Executor, WorkerClass};

use super::writer::game_hash;
use super::{ReplayMismatch, ReplayReport, boundary_build_id};
use crate::assemble;
use crate::game::Game;
use crate::stream::{CookedWorld, simulation_loaders};
use crate::world::WorldConfig;

/// How long the store step sleeps between two looks at what it waits for.
const POLL_INTERVAL: Duration = Duration::from_millis(1);

/// [`replay`](super::replay).
pub(super) async fn run(
    executor: &Executor,
    game: Game,
    cooked: CookedWorld,
    journal: Journal,
) -> Result<ReplayReport> {
    let Journal { header, checkpoint, frames } = journal;
    let atlas = honoured(&header, &checkpoint, &game, &cooked.layout)?;
    let mut simulation = build(executor, &game, header, atlas, &checkpoint)?;
    let mut store = Store::new(executor, cooked.store);
    let mut report = ReplayReport {
        checkpoint: checkpoint.tick,
        last: checkpoint.tick,
        equal: 0,
        unhashed: 0,
        mismatch: None,
    };
    simulation = restore(simulation, &mut store, checkpoint).await?;
    for frame in frames {
        let (tick, recorded) = (frame.tick, frame.hash);
        if tick.0 != report.last.0.wrapping_add(1) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("the frame after tick {} is tick {}'s", report.last.0, tick.0),
            ));
        }
        let input = store.input(frame).await?;
        simulation = simulation.step(executor, input).await?;
        // What the recorder's driver and its caller took: nobody here reads it.
        let lifecycle = simulation.lifecycle_mut();
        drop(lifecycle.take_requests());
        drop(lifecycle.take_exports());
        drop(lifecycle.take_resident_assets());
        drop(lifecycle.take_load_failures());
        drop(lifecycle.take_session_failures());
        drop(lifecycle.take_asset_failures());
        report.last = tick;
        let Some(recorded) = recorded else {
            report.unhashed += 1;
            continue;
        };
        let replayed = simulation.hash()?;
        if replayed != recorded {
            report.mismatch = Some(ReplayMismatch { tick, recorded, replayed });
            break;
        }
        report.equal += 1;
    }
    Ok(report)
}

/// The atlas the header's world is built over, or the first reason why this build, this
/// game or this store cannot honour the journal.
fn honoured(
    header: &JournalHeader,
    checkpoint: &Checkpoint,
    game: &Game,
    layout: &RegionLayout,
) -> Result<RegionAtlas> {
    let build = boundary_build_id().0;
    if header.build != build {
        return Err(Error::new(
            ErrorKind::VersionMismatch,
            format!("the journal is of build {:016x} and this is {build:016x}", header.build),
        ));
    }
    if header.game != game_hash(game) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("the journal is not of the game `{}`", game.name),
        ));
    }
    if header.layout != layout.content_hash() {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "the journal is of another cooked layout than the store's",
        ));
    }
    let atlas = RegionAtlas::from_layout(layout)?;
    if let Some(region) = header.pinned.iter().find(|&&region| atlas.cell(region).is_none()) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("the journal pins region {}, which the layout lacks", region.0),
        ));
    }
    let physics = service_key(SNAPSHOT_NAME);
    if let Some(key) = checkpoint.services.keys().find(|&&key| key != physics) {
        return Err(Error::new(
            ErrorKind::Unsupported,
            format!("the checkpoint holds bytes of service {key:016x}, which this build lacks"),
        ));
    }
    // A fresh world starts at tick zero and the start of its journal restores nothing. Every
    // other checkpoint was taken with the solver's bytes, and without them the replay would
    // step another solver, to a hash that differs some ticks later.
    let start = Checkpoint::start(Tick(0), checkpoint.next_net_id);
    if !checkpoint.services.contains_key(&physics) && *checkpoint != start {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!(
                "the checkpoint at tick {} is no session's start and holds no `{SNAPSHOT_NAME}`",
                checkpoint.tick.0
            ),
        ));
    }
    Ok(atlas)
}

/// The world `header` describes, at the checkpoint's tick, with nothing of the checkpoint
/// but its tick, its counter and its binds. What the header does not carry decides no
/// hashed state and is the headless configuration's.
fn build(
    executor: &Executor,
    game: &Game,
    header: JournalHeader,
    atlas: RegionAtlas,
    checkpoint: &Checkpoint,
) -> Result<Simulation> {
    let [x, y, z] = header.gravity.map(Scalar::from_canonical_bits);
    let config = WorldConfig {
        regions: RegionControl::Anchored { atlas, pinned: header.pinned },
        policy: header.policy,
        physics: PhysicsConfig {
            gravity: Vec3::new(x, y, z),
            region_collision_bytes: header.region_collision_bytes,
            ..PhysicsConfig::default()
        },
        ..WorldConfig::headless()
    };
    let (types, _) = assemble::registry(game)?;
    // The solver's threads end behind the world, unwaited for, as a dropped server's do.
    let (mut builder, _) = assemble::world(executor, game, &config, WorldKind::Server, types)?;
    if let Some(sessions) = game.sessions {
        builder = builder.sessions(sessions());
    }
    builder
        .tick(checkpoint.tick)
        .next_net_id(checkpoint.next_net_id)
        .binds(checkpoint.binds.clone())
        .build()
}

/// `simulation` with what the checkpoint holds: its regions, then the session state over
/// their rows, then the solver, which reads the regions' tables.
async fn restore(
    mut simulation: Simulation,
    store: &mut Store<'_>,
    checkpoint: Checkpoint,
) -> Result<Simulation> {
    let Checkpoint { regions, session, services, .. } = checkpoint;
    let bundles = store.bundles(regions, BTreeMap::new()).await?.0;
    for (region, bundle) in bundles {
        let world = simulation.world_mut();
        world.create_region(RegionConfig { id: region, seed: bundle.seed, mode: bundle.mode })?;
        world.load_region(region, &bundle.baseline, bundle.overlay.as_deref())?;
        for resource in bundle.resources {
            world.insert_region_resource_erased(region, resource)?;
        }
        for resource in bundle.transient_resources {
            world.insert_region_resource_zeroed(region, resource)?;
        }
        if let Some(table) = bundle.assets {
            world.set_region_assets(region, table)?;
        }
    }
    simulation.restore_session(&session)?;
    for (_, bytes) in services {
        // The one service there is (`honoured`). It blocks on the solver's pool, which a
        // worker does as the physics step does.
        let reserved = PhysicsConfig::default().reserved_workers;
        let restored = store.executor.run_job(move |context| {
            context.block_in_place(reserved, || {
                lactose_physics_api::restore_checkpoint(simulation.world_mut(), &bytes)?;
                Ok::<_, Error>(simulation)
            })
        });
        simulation = restored.await??;
    }
    Ok(simulation)
}

/// The store step: what a frame names, asked of the store and waited for.
struct Store<'a> {
    executor: &'a Executor,
    store: Arc<dyn AssetResidency>,
    /// The kinds a world reads. A store with no loader for one publishes it from its index
    /// alone, which would read as a refusal in the replay's world and not in the recorder's.
    kinds: Vec<AssetKind>,
}

/// What a store step makes: the bundles of the regions that load, and the tables that enter.
type Fetched = (BTreeMap<RegionId, RegionBundle>, BTreeMap<RegionId, PinnedTable>);

impl<'a> Store<'a> {
    fn new(executor: &'a Executor, store: Arc<dyn AssetResidency>) -> Self {
        let kinds = simulation_loaders().iter().map(ErasedLoader::kind).collect();
        Self { executor, store, kinds }
    }

    /// The frame the recorder applied.
    async fn input(&mut self, frame: JournalFrame) -> Result<TickInput> {
        let (loaded, assets) = self.bundles(frame.loaded, frame.assets).await?;
        Ok(TickInput {
            time_scale: frame.time_scale,
            failures: frame.failures,
            unloaded: frame.unloaded,
            loaded,
            assets,
            modes: frame.modes,
            sessions: frame.sessions,
            readiness: frame.readiness,
            inputs: frame.inputs,
        })
    }

    /// Asks for every version `loads` and `tables` name, all before it waits for one.
    async fn bundles(
        &mut self,
        loads: BTreeMap<RegionId, JournalLoad>,
        tables: BTreeMap<RegionId, VersionTable>,
    ) -> Result<Fetched> {
        if loads.is_empty() && tables.is_empty() {
            return Ok((BTreeMap::new(), BTreeMap::new()));
        }
        let mut wanted: Vec<(AssetId, Option<AssetVersion>)> = Vec::new();
        for load in loads.values() {
            wanted.push(baseline_of(load));
        }
        for table in loads.values().filter_map(|load| load.assets.as_ref()).chain(tables.values()) {
            wanted.extend(table.iter().map(|(id, version)| (id, Some(version))));
        }
        self.request(wanted).await?;
        let mut bundles = BTreeMap::new();
        for (region, load) in loads {
            let baseline = self.baseline(region, &load).await?;
            let assets = match &load.assets {
                Some(table) => Some(self.pinned(table).await?),
                None => None,
            };
            let bundle = RegionBundle {
                seed: load.seed,
                mode: load.mode,
                baseline,
                overlay: load.overlay,
                resources: load.resources,
                transient_resources: load.transient_resources,
                assets,
            };
            bundles.insert(region, bundle);
        }
        let mut entering = BTreeMap::new();
        for (region, table) in tables {
            entering.insert(region, self.pinned(&table).await?);
        }
        Ok((bundles, entering))
    }

    /// A request is a step of the store, which may wait behind another, so a background
    /// worker makes them.
    async fn request(&self, wanted: Vec<(AssetId, Option<AssetVersion>)>) -> Result<()> {
        let store = Arc::clone(&self.store);
        let requests = self.executor.spawn(WorkerClass::Background, async move {
            for (id, version) in wanted {
                match version {
                    Some(version) => store.request(id, version, LoadPriority::default()),
                    None => store.request_newest(id, LoadPriority::default()),
                }
            }
        });
        requests.await
    }

    async fn baseline(&self, region: RegionId, load: &JournalLoad) -> Result<Arc<Baseline>> {
        let (id, version) = baseline_of(load);
        let handle: UntypedHandle = self
            .resident(|store| match version {
                Some(version) => store.get(id, version),
                None => store.newest(id),
            })
            .await?;
        let baseline = handle.downcast::<RegionBaseline>()?.baseline().clone();
        if baseline.content_hash() != load.baseline_hash {
            return Err(Error::new(
                ErrorKind::NotFound,
                format!(
                    "region {} loads baseline {:016x} and the store holds {:016x} in its name",
                    region.0,
                    load.baseline_hash,
                    baseline.content_hash()
                ),
            ));
        }
        Ok(baseline)
    }

    async fn pinned(&self, table: &VersionTable) -> Result<PinnedTable> {
        let pinned = self.resident(|store| PinnedTable::pin(store, table)).await?;
        let unread =
            |handle: &&UntypedHandle| handle.is_index_only() && self.kinds.contains(&handle.kind());
        if let Some(handle) = pinned.handles().iter().find(unread) {
            return Err(Error::new(
                ErrorKind::NotFound,
                format!(
                    "the store holds asset {:#018x} by its index alone, with no loader for a \
                     kind a world reads",
                    handle.id().to_bits()
                ),
            ));
        }
        Ok(pinned)
    }

    /// Waits until `look` finds what [`request`](Self::request) asked for. A failure is
    /// final: the store is this replay's, and nothing asks twice.
    async fn resident<T>(&self, look: impl Fn(&dyn AssetResidency) -> Readiness<T>) -> Result<T> {
        loop {
            match look(&*self.store) {
                Readiness::Ready(value) => return Ok(value),
                Readiness::Failed(failure) => return Err(failure.into()),
                Readiness::Pending => {
                    self.executor.sleep_until(Instant::now() + POLL_INTERVAL).await?;
                }
            }
        }
    }
}

/// The baseline `load` names: its ID is a function of its content hash, and its version the
/// one the load's table has for it. A load whose table does not name it takes the version
/// the store's index does, which is a pack format's and not the baseline's.
fn baseline_of(load: &JournalLoad) -> (AssetId, Option<AssetVersion>) {
    let id = RegionBaseline::id(load.baseline_hash);
    (id, load.assets.as_ref().and_then(|table| table.get(id)))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::num::NonZeroU64;

    use lactose_asset::RegionBaselineLoader;
    use lactose_asset_api::{AssetFailure, AssetSet, Loader};
    use lactose_bundle::{ComponentData, Overlay};
    use lactose_core::{ComponentKey, PlayerId};
    use lactose_ecs::RegionMode;
    use lactose_sim::journal::SessionId;
    use lactose_sim::{
        PlayerSample, ReadinessChange, RegionCell, RegionPolicy, SessionEvent, TimeScale,
    };

    use super::*;
    use crate::server::tests::{Answers, EMPTY};

    /// The replayed world holds the header's radii. No hash shows the streaming radius: it
    /// decides which regions a world asks for, and a replay drops every request.
    #[test]
    fn a_replays_world_has_the_headers_policy() {
        let executor = Executor::builder().frame_workers(1).background_workers(1).build().unwrap();
        let policy = RegionPolicy { activation_radius: 3, streaming_radius: 5, release_radius: 8 };
        let header = JournalHeader {
            session: SessionId([0; 16]),
            build: 0,
            game: 0,
            layout: 0,
            policy,
            pinned: BTreeSet::new(),
            gravity: [0; 3],
            region_collision_bytes: 0,
        };
        let mut atlas = RegionAtlas::new();
        atlas.insert(RegionId(1), RegionCell { x: 0, y: 0 }).unwrap();
        let start = Checkpoint::start(Tick(0), NonZeroU64::MIN);
        let simulation = build(&executor, &EMPTY, header, atlas, &start).unwrap();
        assert_eq!(simulation.world().resource::<RegionPolicy>(), Some(&policy));
        drop(simulation);
        executor.shutdown();
    }

    /// The baseline of a region that names `assets`, published in `store` at `version`: its
    /// hash, and the table that names it.
    fn published(store: &Answers, assets: AssetSet, version: u64) -> (u64, VersionTable) {
        let baseline = Baseline::from_rows(assets, [], []).unwrap();
        let (id, cooked) = RegionBaseline::cook(&baseline);
        let asset = RegionBaselineLoader.load(&cooked.bytes, &[]).unwrap();
        let version = AssetVersion::from_bits(version).unwrap();
        store.publish(UntypedHandle::new(id, version, asset));
        (baseline.content_hash(), VersionTable::from_iter([(id, version)]))
    }

    /// Every field of a frame reaches the input the replay steps, and every field of that
    /// input the frame a server records: a frame with each of them set goes round. Every type
    /// is written or taken apart with no `..`, so a field added to one fails the build here.
    #[test]
    fn a_frame_with_every_field_set_is_the_input_a_replay_steps() {
        let executor = Executor::builder().frame_workers(1).background_workers(1).build().unwrap();
        let answers = Arc::new(Answers::default());
        let (baseline, table) = published(&answers, AssetSet::new(), 2);
        let named = AssetSet::from_iter([RegionBaseline::id(baseline)]);
        let (_, entering) = published(&answers, named, 3);
        let load = JournalLoad {
            seed: 4,
            mode: RegionMode::Simulated,
            baseline_hash: baseline,
            overlay: Some(Arc::new(Overlay::new(baseline, [], []).unwrap())),
            resources: vec![ComponentData { component: ComponentKey(5), bytes: vec![6, 7] }],
            transient_resources: vec![ComponentKey(8)],
            assets: Some(table),
        };
        let player = PlayerId(9);
        let frame = JournalFrame {
            tick: Tick(10),
            time_scale: Some(TimeScale { thousandths: 11 }),
            failures: vec![AssetFailure {
                id: AssetId::from_name("replay_test/failed"),
                version: AssetVersion::from_bits(12),
                kind: ErrorKind::Unsupported,
            }],
            unloaded: BTreeSet::from([RegionId(13)]),
            loaded: BTreeMap::from([(RegionId(14), load)]),
            assets: BTreeMap::from([(RegionId(15), entering)]),
            modes: BTreeMap::from([(RegionId(16), RegionMode::Replicated)]),
            sessions: BTreeMap::from([(player, SessionEvent::Join { region: RegionId(17) })]),
            readiness: BTreeMap::from([((player, RegionId(18)), ReadinessChange::Ready)]),
            inputs: BTreeMap::from([(
                player,
                PlayerSample { input_tick: Tick(19), substituted: true, sample: vec![20] },
            )]),
            hash: None,
        };

        let mut store = Store::new(&executor, answers);
        let input = executor.block_on(store.input(frame.clone())).unwrap();
        assert_eq!(JournalFrame::record(frame.tick, &input), frame);
        let TickInput {
            time_scale,
            failures,
            unloaded,
            loaded,
            assets,
            modes,
            sessions,
            readiness,
            inputs,
        } = input;
        assert!(time_scale.is_some() && !readiness.is_empty() && !inputs.is_empty());
        assert_eq!([failures.len(), unloaded.len(), assets.len(), modes.len()], [1; 4]);
        assert_eq!([sessions.len(), loaded.len()], [1; 2]);
        for bundle in loaded.into_values() {
            let RegionBundle {
                seed,
                mode,
                baseline: loads,
                overlay,
                resources,
                transient_resources,
                assets,
            } = bundle;
            assert_eq!((seed, mode, loads.content_hash()), (4, RegionMode::Simulated, baseline));
            assert!(overlay.is_some() && assets.is_some());
            assert_eq!([resources.len(), transient_resources.len()], [1; 2]);
        }
        executor.shutdown();
    }
}
