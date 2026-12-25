//! The messages of the reliable ordered channel, both ways.

use std::sync::Arc;

use lactose_asset_api::{AssetFailure, AssetId, AssetVersion, VersionTable};
use lactose_bundle::{ComponentData, Overlay};
use lactose_core::{PlayerId, Result, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_net_api::{OverlayPayload, RegionChange, RegionRelevance};
use lactose_net_host::message::{ClientReady, JoinAccepted, ResyncReason, ResyncRequest};
use lactose_net_host::wire::MAX_ENTITIES_PER_CLIENT;
use lactose_sim::{AssetFailureEvent, TimeScale};

use super::bytes::{Reader, Sink, append, ascending, invalid};
use super::state::{read_statements, write_statement};
use super::{ClientMessage, FullFrame, ServerMessage, WireSchema};

const ACCEPTED: u8 = 0x01;
const FULL: u8 = 0x02;
const REGION: u8 = 0x03;
const FAILURE: u8 = 0x04;
const TIME_SCALE: u8 = 0x05;

const READY: u8 = 0x21;
const RESYNC: u8 = 0x22;

const RELEVANT: u8 = 1;
const IRRELEVANT: u8 = 2;
const ASSETS: u8 = 3;
const MODE: u8 = 4;

const SIMULATED: u8 = 0;
const FROZEN: u8 = 1;

const COOKED: u8 = 0;
const OVERLAY: u8 = 1;

const FAILED: u8 = 1;
const BEHIND: u8 = 2;
const DIVERGED: u8 = 3;

/// The least bytes of a full frame's region: its key; seed, hash, mode, overlay tag, two
/// counts and the table's flag.
const LEAST_REGION: usize = 8 + LEAST_RELEVANCE;
const LEAST_RELEVANCE: usize = 8 + 8 + 1 + 1 + 2 + 2 + 1;
/// A resource's key and its length.
const LEAST_RESOURCE: usize = 10;
const COMPONENT_KEY_BYTES: usize = 8;
/// An asset's ID and its version.
const VERSION_BYTES: usize = 16;

impl WireSchema {
    pub(super) fn append_message(&self, message: &ServerMessage, out: &mut Vec<u8>) -> Result<()> {
        append(out, |out| match message {
            ServerMessage::Accepted(accepted) => {
                out.u8(ACCEPTED);
                out.u32(accepted.player.0);
                out.u32(accepted.tick.0);
                out.key(accepted.entity)
            }
            ServerMessage::Full(frame) => {
                out.u8(FULL);
                self.write_full(frame, out)
            }
            ServerMessage::Region { stamp, region, change } => {
                out.u8(REGION);
                out.u32(stamp.0);
                out.u64(region.0);
                write_change(*stamp, *region, change, out)
            }
            ServerMessage::Failure(event) => {
                out.u8(FAILURE);
                write_failure(event, out);
                Ok(())
            }
            ServerMessage::TimeScale { from, scale } => {
                out.u8(TIME_SCALE);
                out.u32(from.0);
                out.u32(scale.thousandths);
                Ok(())
            }
        })
    }

    pub(super) fn read_message(&self, bytes: &[u8]) -> Result<ServerMessage> {
        let mut bytes = Reader::new(bytes);
        let message = match bytes.u8()? {
            ACCEPTED => ServerMessage::Accepted(JoinAccepted {
                player: PlayerId(bytes.u32()?),
                tick: bytes.tick()?,
                entity: bytes.key()?,
            }),
            FULL => ServerMessage::Full(self.read_full(&mut bytes)?),
            REGION => {
                let (stamp, region) = (bytes.tick()?, bytes.region()?);
                let change = read_change(stamp, region, &mut bytes)?;
                ServerMessage::Region { stamp, region, change }
            }
            FAILURE => ServerMessage::Failure(read_failure(&mut bytes)?),
            TIME_SCALE => ServerMessage::TimeScale {
                from: bytes.tick()?,
                scale: TimeScale { thousandths: bytes.u32()? },
            },
            _ => return Err(invalid("a message no server sends")),
        };
        bytes.finish()?;
        Ok(message)
    }

    fn write_full(&self, frame: &FullFrame, out: &mut Vec<u8>) -> Result<()> {
        self.check_full(frame)?;
        out.u32(frame.tick.0);
        out.u8(frame.epoch);
        out.u32(frame.time_scale.thousandths);
        out.u32(frame.applied_input.0);
        out.count_u16(frame.regions.len())?;
        for relevance in &frame.regions {
            // The frame's tick stamps every region in it, and no region says so itself.
            if relevance.stamp != frame.tick {
                return Err(invalid("a full frame's region was cut at another tick"));
            }
            out.u64(relevance.region.0);
            write_relevance(relevance, out)?;
        }
        out.count_u16(frame.spawns.len())?;
        for spawn in &frame.spawns {
            self.write_spawn(spawn, out)?;
        }
        out.count_u16(frame.statements.len())?;
        frame.statements.iter().try_for_each(|statement| write_statement(out, statement))
    }

    fn read_full(&self, bytes: &mut Reader<'_>) -> Result<FullFrame> {
        let tick = bytes.tick()?;
        let (epoch, thousandths) = (bytes.u8()?, bytes.u32()?);
        let applied_input = bytes.tick()?;
        let regions = usize::from(bytes.u16()?);
        let regions = bytes.list(regions, LEAST_REGION, |bytes| {
            let region = bytes.region()?;
            read_relevance(tick, region, bytes).map(Arc::new)
        })?;
        let spawns = usize::from(bytes.u16()?);
        let spawns = self.read_spawns(spawns, bytes)?;
        let statements = usize::from(bytes.u16()?);
        let statements = read_statements(statements, bytes)?;
        let time_scale = TimeScale { thousandths };
        let frame =
            FullFrame { tick, epoch, time_scale, applied_input, regions, spawns, statements };
        self.check_full(&frame)?;
        Ok(frame)
    }

    fn check_full(&self, frame: &FullFrame) -> Result<()> {
        if frame.spawns.len() > MAX_ENTITIES_PER_CLIENT {
            return Err(invalid("a full frame names more entities than a client holds"));
        }
        ascending(
            frame.regions.iter().map(|relevance| relevance.region),
            "a full frame's regions are out of order",
        )?;
        self.check_spawns(&frame.spawns)?;
        self.check_statements(&frame.statements)
    }
}

fn write_change(
    stamp: Tick,
    region: RegionId,
    change: &RegionChange,
    out: &mut Vec<u8>,
) -> Result<()> {
    match change {
        RegionChange::Relevant(relevance) => {
            if (relevance.region, relevance.stamp) != (region, stamp) {
                return Err(invalid("a relevance is of another region or tick than its message"));
            }
            out.u8(RELEVANT);
            write_relevance(relevance, out)?;
        }
        RegionChange::Irrelevant => out.u8(IRRELEVANT),
        RegionChange::Assets(table) => {
            out.u8(ASSETS);
            write_table(table, out)?;
        }
        RegionChange::Mode(mode) => {
            out.u8(MODE);
            write_mode(*mode, out)?;
        }
    }
    Ok(())
}

fn read_change(stamp: Tick, region: RegionId, bytes: &mut Reader<'_>) -> Result<RegionChange> {
    Ok(match bytes.u8()? {
        RELEVANT => RegionChange::Relevant(read_relevance(stamp, region, bytes)?),
        IRRELEVANT => RegionChange::Irrelevant,
        ASSETS => RegionChange::Assets(read_table(bytes)?),
        MODE => RegionChange::Mode(read_mode(bytes)?),
        _ => return Err(invalid("a region's change is not listed")),
    })
}

pub(super) fn write_relevance(relevance: &RegionRelevance, out: &mut Vec<u8>) -> Result<()> {
    check_resources(relevance)?;
    out.u64(relevance.seed);
    out.u64(relevance.baseline_hash);
    write_mode(relevance.mode, out)?;
    match &relevance.overlay {
        OverlayPayload::Cooked => out.u8(COOKED),
        OverlayPayload::Full(overlay) => {
            let overlay = overlay.encode();
            out.u8(OVERLAY);
            out.count_u32(overlay.len())?;
            out.bytes(&overlay);
        }
        OverlayPayload::Digest(_) => {
            return Err(invalid("no digest of an overlay is sent at milestone 4"));
        }
    }
    out.count_u16(relevance.resources.len())?;
    for resource in &relevance.resources {
        out.u64(resource.component.0);
        out.count_u16(resource.bytes.len())?;
        out.bytes(&resource.bytes);
    }
    out.count_u16(relevance.transient_resources.len())?;
    relevance.transient_resources.iter().for_each(|resource| out.u64(resource.0));
    out.u8(u8::from(relevance.assets.is_some()));
    match &relevance.assets {
        Some(table) => write_table(table, out),
        None => Ok(()),
    }
}

fn read_relevance(
    stamp: Tick,
    region: RegionId,
    bytes: &mut Reader<'_>,
) -> Result<RegionRelevance> {
    let (seed, baseline_hash) = (bytes.u64()?, bytes.u64()?);
    let mode = read_mode(bytes)?;
    let overlay = match bytes.u8()? {
        COOKED => OverlayPayload::Cooked,
        OVERLAY => {
            let len = bytes.u32()? as usize;
            let overlay = Overlay::decode(bytes.take(len)?)
                .map_err(|_| invalid("a relevance's overlay does not decode"))?;
            OverlayPayload::Full(Arc::new(overlay))
        }
        _ => return Err(invalid("an overlay's tag is not listed")),
    };
    let resources = usize::from(bytes.u16()?);
    let resources = bytes.list(resources, LEAST_RESOURCE, |bytes| {
        let component = bytes.component()?;
        let len = usize::from(bytes.u16()?);
        Ok(ComponentData { component, bytes: bytes.take(len)?.to_vec() })
    })?;
    let transient = usize::from(bytes.u16()?);
    let transient_resources = bytes.list(transient, COMPONENT_KEY_BYTES, Reader::component)?;
    let assets = match bytes.u8()? {
        0 => None,
        1 => Some(read_table(bytes)?),
        _ => return Err(invalid("a table's flag is neither 0 nor 1")),
    };
    let relevance = RegionRelevance {
        region,
        stamp,
        mode,
        seed,
        baseline_hash,
        overlay,
        resources,
        transient_resources,
        assets,
    };
    check_resources(&relevance)?;
    Ok(relevance)
}

/// Whether the values fit the registry is for whoever loads the region: a resource's bytes
/// carry their length, so the wire needs none.
fn check_resources(relevance: &RegionRelevance) -> Result<()> {
    let resources = relevance.resources.iter().map(|resource| resource.component);
    ascending(resources, "a region's resources are out of order")?;
    ascending(&relevance.transient_resources, "a region's transient resources are out of order")
}

fn write_mode(mode: RegionMode, out: &mut Vec<u8>) -> Result<()> {
    out.u8(match mode {
        RegionMode::Simulated => SIMULATED,
        RegionMode::Frozen => FROZEN,
        RegionMode::Replicated => return Err(invalid("a server's region is not replicated")),
    });
    Ok(())
}

fn read_mode(bytes: &mut Reader<'_>) -> Result<RegionMode> {
    match bytes.u8()? {
        SIMULATED => Ok(RegionMode::Simulated),
        FROZEN => Ok(RegionMode::Frozen),
        _ => Err(invalid("a region's mode is not listed")),
    }
}

fn write_table(table: &VersionTable, out: &mut Vec<u8>) -> Result<()> {
    out.count_u32(table.len())?;
    for (id, version) in table.iter() {
        out.u64(id.to_bits());
        out.u64(version.to_bits());
    }
    Ok(())
}

fn read_table(bytes: &mut Reader<'_>) -> Result<VersionTable> {
    let count = bytes.u32()? as usize;
    let versions = bytes.list(count, VERSION_BYTES, |bytes| {
        let (id, version) = (AssetId::from_bits(bytes.u64()?), bytes.u64()?);
        // A table ignores the first and cannot hold the second.
        match AssetVersion::from_bits(version) {
            Some(version) if !id.is_none() => Ok((id, version)),
            _ => Err(invalid("a version table names no asset, or no version of one")),
        }
    })?;
    ascending(versions.iter().map(|&(id, _)| id), "a version table is out of order")?;
    Ok(versions.into_iter().collect())
}

fn write_failure(event: &AssetFailureEvent, out: &mut Vec<u8>) {
    out.u32(event.tick.0);
    out.bytes(&event.failure.to_bytes());
}

fn read_failure(bytes: &mut Reader<'_>) -> Result<AssetFailureEvent> {
    let tick = bytes.tick()?;
    let failure = AssetFailure::from_bytes(&bytes.array()?)
        .ok_or_else(|| invalid("an asset failure's kind is not listed"))?;
    Ok(AssetFailureEvent { tick, failure })
}

pub(super) fn write_client_message(message: &ClientMessage, out: &mut Vec<u8>) {
    match message {
        ClientMessage::Ready(ready) => {
            out.u8(READY);
            out.u64(ready.region.0);
            out.u32(ready.tick.0);
        }
        ClientMessage::Resync(request) => {
            out.u8(RESYNC);
            out.u32(request.tick.0);
            match &request.reason {
                ResyncReason::AssetFailure(event) => {
                    out.u8(FAILED);
                    write_failure(event, out);
                }
                ResyncReason::BehindCatchUp => out.u8(BEHIND),
                ResyncReason::Divergence { region } => {
                    out.u8(DIVERGED);
                    out.u64(region.0);
                }
            }
        }
    }
}

pub(super) fn read_client_message(bytes: &[u8]) -> Result<ClientMessage> {
    let mut bytes = Reader::new(bytes);
    let message = match bytes.u8()? {
        READY => ClientMessage::Ready(ClientReady { region: bytes.region()?, tick: bytes.tick()? }),
        RESYNC => ClientMessage::Resync(ResyncRequest {
            tick: bytes.tick()?,
            reason: match bytes.u8()? {
                FAILED => ResyncReason::AssetFailure(read_failure(&mut bytes)?),
                BEHIND => ResyncReason::BehindCatchUp,
                DIVERGED => ResyncReason::Divergence { region: bytes.region()? },
                _ => return Err(invalid("a resync's reason is not listed")),
            },
        }),
        _ => return Err(invalid("a message no client sends")),
    };
    bytes.finish()?;
    Ok(message)
}
