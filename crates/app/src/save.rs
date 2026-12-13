//! The save path from the sync point to the slot's bytes and the load path from the slot's
//! bytes to a server's driver (architecture sections 15.2, 15.3 and 15.5; D129; D175).
//! `lactose-persist` is pure over its arguments; this is where its calls are placed on
//! threads. The bytes meet a file through `lactose_io::Io::replace`, which the headless
//! app calls and nothing here wraps.

use std::collections::BTreeMap;
use std::future::Future;
use std::num::NonZeroU64;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use lactose_core::{Error, ErrorKind, NetId, PredictionKey, Result, Tick};
use lactose_ecs::RegionId;
use lactose_persist::Container;

use crate::game::Game;
use crate::policy::{ErrorPolicy, Source};
use crate::stream::StoredRegion;

/// Every region's saved state at one tick: what a container's front decodes to ([`load`])
/// and what a save point yields (`Server::save_point`), the one shape `Start::Loaded` and
/// `Server::encode_save` take, so a save point can start a server without a file between.
#[derive(Clone, Debug)]
pub struct SavedWorld {
    /// The saved tick, for `SimulationBuilder::tick`: the first step runs the tick after it.
    pub tick: Tick,
    /// The saved counter, for `SimulationBuilder::next_net_id`.
    pub next_net_id: NonZeroU64,
    /// One entry per region, in ascending region order: from a file, each section carried
    /// unread (`StoredRegion::Section`); from a save point, the loaded regions' exports
    /// diffed and the driver's stored regions as it held them.
    pub regions: BTreeMap<RegionId, StoredRegion>,
    /// Every bind the saved regions' records make (D142), which `build_server` gives the
    /// builder before any region loads: from a file, `ContainerIndex::binds` over the
    /// block beside the index; from a save point, the records' and the sections' binds
    /// joined.
    pub binds: BTreeMap<PredictionKey, NetId>,
}

/// Decodes the front of a save for a fresh process: `Container::index_len` and
/// `Container::index` over the file's front, `ContainerIndex::binds` for the saved world's
/// binds, and `Container::carry` for every entry of the index, which checks each
/// section's length and hash and decompresses nothing. It fetches no baseline and decodes
/// no section: a section that cannot load is found when its region is wanted, as that
/// region's `StreamRefusal::Load` alone (`README.md`, "Streaming", *Saves*). Synchronous,
/// on the thread that starts the binary, before any world exists. `game` names the
/// registry a section is staged against when its region is wanted, which the load itself
/// reads nothing of. The first error ends the load with nothing built; the policy's
/// response to [`Source::Load`](crate::Source::Load) is `Stop`.
pub fn load(game: &Game, container: &[u8]) -> Result<SavedWorld> {
    let _ = game;
    decode(container).inspect_err(|error| {
        ErrorPolicy::MILESTONE_1.decide(Source::Load, error);
    })
}

/// [`load`] before the policy sees its error.
fn decode(container: &[u8]) -> Result<SavedWorld> {
    let len = Container::index_len(container)?;
    let front = container.get(..len).ok_or_else(|| {
        Error::new(ErrorKind::InvalidData, "the file ends inside its header and index")
    })?;
    let index = Container::index(front)?;
    let binds = index.binds()?;
    let mut regions = BTreeMap::new();
    for entry in &index.regions {
        let section = usize::try_from(entry.offset)
            .ok()
            .zip(usize::try_from(entry.compressed_bytes).ok())
            .and_then(|(offset, bytes)| container.get(offset..offset.checked_add(bytes)?))
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::InvalidData,
                    format!("the section of region {} lies beyond the file", entry.region.0),
                )
            })?;
        let carried = Container::carry(&index, entry.region, section)?;
        regions.insert(entry.region, StoredRegion::Section(Arc::new(carried)));
    }
    let header = index.header;
    Ok(SavedWorld { tick: header.tick, next_net_id: header.next_net_id, regions, binds })
}

/// The binds of `regions`, a save point's: each one's records' own binds
/// (`RegionRecords::binds`) or a carried section's, joined. `InvalidData` for one
/// prediction key under two `NetId`s or one `NetId` under two prediction keys, naming the
/// key, the `NetId`s and the regions in ascending order, as `Loader::binds` refuses them.
pub(crate) fn saved_binds(
    regions: &BTreeMap<RegionId, StoredRegion>,
) -> Result<BTreeMap<PredictionKey, NetId>> {
    let mut by_key: BTreeMap<PredictionKey, (NetId, RegionId)> = BTreeMap::new();
    let mut by_net: BTreeMap<NetId, (PredictionKey, RegionId)> = BTreeMap::new();
    for (&region, stored) in regions {
        let list = match stored {
            StoredRegion::Records { records, .. } => records.binds()?,
            StoredRegion::Section(section) => section.binds().to_vec(),
        };
        for (predicted, id) in list {
            if let Some(&(net, first)) = by_key.get(&predicted)
                && net != id
            {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!(
                        "{predicted:?} is bound to {net:?} in region {} and to {id:?} in region {}",
                        first.0, region.0
                    ),
                ));
            }
            if let Some(&(other, first)) = by_net.get(&id)
                && other != predicted
            {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!(
                        "{id:?} is bound to {other:?} in region {} and to {predicted:?} in region \
                         {}",
                        first.0, region.0
                    ),
                ));
            }
            by_key.insert(predicted, (id, region));
            by_net.insert(id, (predicted, region));
        }
    }
    Ok(by_key.into_iter().map(|(predicted, (net, _))| (predicted, net)).collect())
}

/// A save being encoded: one background task per region, then the assembly. See
/// [`Server::encode_save`](crate::Server::encode_save).
#[must_use = "futures do nothing unless awaited"]
pub struct SaveEncode {
    run: Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send>>,
}

impl SaveEncode {
    /// The encode in flight.
    pub(crate) fn new(run: Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send>>) -> Self {
        Self { run }
    }
}

impl Future for SaveEncode {
    type Output = Result<Vec<u8>>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.run.as_mut().poll(cx)
    }
}
