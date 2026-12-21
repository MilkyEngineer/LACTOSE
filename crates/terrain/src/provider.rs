//! The provider (`README.md`, "The provider"): the terrain as a `RenderFeature` the client
//! registers with its renderer, what it is made with, a region's arrival at it and
//! departure from it, the end of a frame, and its memory by pool.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lactose_asset_api::AssetHandle;
use lactose_core::{Error, ErrorKind, Result};
use lactose_ecs::RegionId;
use lactose_math::Scalar;
use lactose_renderer::graph::{BufferAccess, BufferImport, BufferUse, CopyPassDecl, FrameDecl};
use lactose_renderer::{
    ColourTargets, FeatureView, GeometryDraws, PassType, PoolUse, RegionArrival, RenderFeature,
    StagePair, Target,
};
use lactose_rhi_api::{
    BufferCopy, BufferDesc, BufferHandle, BufferState, BufferUsage, CookedShader, Cull, Device,
    Format, GraphicsPipelineDesc, GraphicsPipelineHandle, MemoryClass, QueueRole, ShaderStage,
    Sharing, StageDesc, StateOn, TimelinePoint,
};

use crate::{HeightTile, TerrainPush, TileEntry, clipmap, region_side, tile_asset};

/// The terrain's one surface: what its fragment stage packs for every pixel, with the
/// face's normal. The rest of the sample is constant: an alpha of one, no emission, a
/// metallic factor of zero, an occlusion of one and `SurfaceSample::STANDARD`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TerrainSurface {
    /// The base colour, linear, each channel from zero to one.
    pub base_colour: [f32; 3],
    /// The perceptual roughness, from zero to one.
    pub roughness: f32,
}

/// What a [`Terrain`] is made with. Every capacity is fixed for the provider's life
/// (decision 5.14): nothing it holds grows.
#[derive(Clone, Copy, Debug)]
pub struct TerrainDesc<'a> {
    /// The side of the world's regions in metres, which every tile admitted has: one
    /// [`region_side`](crate::region_side) accepts.
    pub side: u32,
    /// The tiles on the device at most: the regions with a terrain the client holds at
    /// once. At least one.
    pub capacity: u32,
    /// The tile table's width in entries: a power of two, at most
    /// [`Terrain::TABLE_MAX`]. Two regions whose cells differ by a whole number of
    /// widths on both axes share an entry and are never held together, so a client makes
    /// it at least the width, in regions, of the square its streaming holds.
    pub table: u32,
    /// The tiles that may be on their way to the device at once: the slots of the
    /// staging buffer. At least one and at most `capacity`. A tile that finds none free
    /// waits for one.
    pub staging: u32,
    /// The terrain's two cooked stages, for the device's backend, each held to its row
    /// (`README.md`, "The stages"): a push block of
    /// [`TerrainPush::BYTES`](crate::TerrainPush::BYTES), no heap and no specialisation
    /// constant; the fragment stage's `outputs` are `Target::G_BUFFER_MASK` and its
    /// `inputs` zero.
    pub stages: StagePair<'a>,
    /// The format of the lit target, the renderer's `Shaders::target`: the pipeline is
    /// made with `ColourTargets::of(PassType::GBuffer, lit)`.
    pub lit: Format,
    /// The surface.
    pub surface: TerrainSurface,
}

impl TerrainDesc<'_> {
    /// The bytes of one tile's samples on the device: `4 * (side + 1) * (side + 1)`.
    #[must_use]
    pub const fn tile_bytes(&self) -> u64 {
        let n = self.side as u64 + 1;
        n.saturating_mul(n).saturating_mul(4)
    }

    /// The bytes of the tiles buffer, `MemoryClass::Device` with the usages
    /// `DEVICE_ADDRESS | COPY_DESTINATION`: the table's `16 * table * table`, then
    /// [`tile_bytes`](Self::tile_bytes) for each of `capacity` tiles. What a budget counts
    /// for a description, with no device. [`Terrain::new`] refuses a description where it
    /// is 2^32 or more.
    #[must_use]
    pub const fn device_bytes(&self) -> u64 {
        let table = self.table as u64;
        let tiles = (self.capacity as u64).saturating_mul(self.tile_bytes());
        table.saturating_mul(table).saturating_mul(TileEntry::BYTES as u64).saturating_add(tiles)
    }

    /// The bytes of the staging buffer, `MemoryClass::Upload` with the usage
    /// `COPY_SOURCE`: a table of empty entries, `16 * table * table`, which stays as it
    /// was written, then for each of `staging` slots an entry and a tile's samples.
    #[must_use]
    pub const fn upload_bytes(&self) -> u64 {
        let table = self.table as u64;
        let slot = self.tile_bytes().saturating_add(TileEntry::BYTES as u64);
        let slots = (self.staging as u64).saturating_mul(slot);
        table.saturating_mul(table).saturating_mul(TileEntry::BYTES as u64).saturating_add(slots)
    }
}

/// A pool of the terrain: one fixed capacity of [`TerrainDesc`], in the unit its
/// description counts in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum TerrainPool {
    /// [`TerrainDesc::capacity`], in tiles.
    Tiles,
    /// The table, in entries: `table * table`. `refused` counts the arrivals whose entry
    /// a region at another cell held.
    Table,
    /// [`TerrainDesc::staging`], in slots: `used` is the slots a later write must still
    /// wait for. Nothing is refused of it: a tile that finds no slot free waits.
    Staging,
}

impl TerrainPool {
    /// How many pools there are.
    pub const COUNT: usize = 3;

    /// The pools, in declaration order.
    pub const ALL: [Self; Self::COUNT] = [Self::Tiles, Self::Table, Self::Staging];

    /// The pool's index in [`ALL`](Self::ALL) and in [`TerrainMemory::pools`].
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// The terrain's memory, by pool (decision 5.14) and by class.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TerrainMemory {
    /// Each pool's use, by its index in [`TerrainPool::ALL`].
    pub pools: [PoolUse; TerrainPool::COUNT],
    /// The bytes of the tiles buffer: [`TerrainDesc::device_bytes`].
    pub device_bytes: u64,
    /// The bytes of the staging buffer: [`TerrainDesc::upload_bytes`].
    pub upload_bytes: u64,
}

/// What the terrain did since it was made.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct TerrainStats {
    /// The arrivals that brought a tile and were accepted.
    pub admitted: u64,
    /// The arrivals refused, for any reason.
    pub refused: u64,
    /// The releases of a region that held a tile.
    pub released: u64,
    /// The accepted arrivals whose tile found no staging slot free and waited.
    pub waited: u64,
    /// The tiles a submitted frame carried to the device.
    pub carried: u64,
}

/// How far a held region's tile has got.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TileStatus {
    /// The region's cell, the tile's.
    pub cell: [i32; 2],
    /// The bytes no submitted frame has carried yet of the tile: its samples and its
    /// table entry, or zero. At zero every frame declared from now on draws the
    /// region's terrain, until its release.
    pub pending: u64,
}

/// The terrain: the clipmap, drawn into the geometry pass from the tiles of the regions
/// it holds. Made by the client binary when it makes its renderer, registered with
/// `Renderer::add_feature`, and reached again through `Renderer::feature_mut` for every
/// call below that takes `&mut self` (`README.md`, "The provider" and "What the client
/// calls").
///
/// It owns two buffers and one pipeline on the device it was made for, and takes no
/// heap slot. `Send + Sync`, as every `RenderFeature` is: `geometry` and the recorders
/// it adds read it through `&self`, and the one thing `geometry` writes is the declared
/// word, an atomic (`README.md`, "Concurrency").
pub struct Terrain {
    /// The device the buffers and the pipeline are on.
    device: Arc<dyn Device>,
    /// What the last `geometry` declared: the change count it read, plus one, or zero
    /// where none has since the last frame ended.
    declared: AtomicU64,
    /// What the description fixed.
    fixed: Fixed,
    /// The two buffers and the pipeline.
    made: Made,
    /// The tiles held, by tile slot.
    held: Vec<Option<Held>>,
    /// The tile slots whose samples wait for a staging slot, in admission order.
    waiting: VecDeque<u32>,
    /// The staging slots.
    slots: Vec<Slot>,
    /// Each table entry's emptying, by its index.
    entries: Vec<Emptied>,
    /// Whether the whole empty table is owed: from `new` until a frame that carried it is
    /// submitted. While it is, no frame has carried a tile.
    empty_table: bool,
    /// Whether the tiles buffer is in `ShaderRead` on the graphics queue: a submitted frame
    /// named it and none was torn since.
    tiles_known: bool,
    /// The same of the staging buffer and `CopySource`.
    staging_known: bool,
    /// The calls through `&mut` so far: the count `geometry` reads.
    change: u64,
    /// What the frame of the last declared word named, taken at the first call through
    /// `&mut` after its `geometry`, before anything it named can change.
    settled: Settled,
    /// Each pool's peak, by `TerrainPool::index`.
    peaks: [u64; TerrainPool::COUNT],
    /// Each pool's refusals, by `TerrainPool::index`.
    refused: [u64; TerrainPool::COUNT],
    /// What the terrain did.
    stats: TerrainStats,
}

impl Terrain {
    /// The pipelines a terrain makes: one graphics pipeline, at `Terrain::new`
    /// (architecture section 12.5: every pipeline at load).
    pub const PIPELINES: u32 = 1;

    /// The heap slots a terrain takes of `HeapLayout::caller`: none. A tile is read by
    /// address.
    pub const HEAP_SLOTS: u32 = 0;

    /// The widest table: 256 entries a side.
    pub const TABLE_MAX: u32 = 256;

    /// [`RenderFeature::label`]'s answer, and the head of each label the terrain gives
    /// a buffer, a pass or a pipeline.
    pub const LABEL: &'static str = "terrain";

    /// A terrain on `device`: the tiles buffer, `MemoryClass::Device` with the usages
    /// `DEVICE_ADDRESS | COPY_DESTINATION`; the staging buffer, `MemoryClass::Upload` with
    /// the usage `COPY_SOURCE`, its table of empty entries written and then flushed with
    /// `flush_buffer`; and the pipeline. It holds no region.
    ///
    /// The tiles buffer is never written by the host. Its empty table is owed from the
    /// start: the first frame `geometry` is called in copies it, from the staging
    /// buffer's empty table, alone, and draws nothing; a tile admitted before that frame
    /// is carried by the next one (`README.md`, "One frame's delay at start").
    ///
    /// # Errors
    ///
    /// After an error nothing the call made is left on the device.
    /// `ErrorKind::InvalidData`, naming the field: a `side`
    /// [`region_side`](crate::region_side) would refuse; a `capacity` of zero; a `table`
    /// that is zero, not a power of two or over [`TABLE_MAX`](Self::TABLE_MAX); a
    /// `staging` of zero or over `capacity`; a tiles buffer of 4 GiB or more,
    /// [`TerrainDesc::device_bytes`] of 2^32 or more, so that every word index is below
    /// 2^30 and four times it is a `u32`; a surface with a channel or a roughness that is
    /// not from zero to one; a stage that misses its row, naming the stage and the field. Then
    /// what the device returns for a buffer or the pipeline.
    pub fn new(device: Arc<dyn Device>, desc: &TerrainDesc<'_>) -> Result<Self> {
        let fixed = Fixed::of(desc)?;
        hold("vertex", desc.stages.vertex, ShaderStage::Vertex, 0)?;
        hold("fragment", desc.stages.fragment, ShaderStage::Fragment, Target::G_BUFFER_MASK)?;
        let made = Made::new(&*device, desc, &fixed)?;
        let table = fixed.table as usize * fixed.table as usize;
        let slot = Slot { tile: None, reads: Reads::Free };
        Ok(Self {
            device,
            declared: AtomicU64::new(0),
            fixed,
            made,
            held: (0..fixed.capacity).map(|_| None).collect(),
            waiting: VecDeque::with_capacity(fixed.capacity as usize),
            slots: vec![slot; fixed.staging as usize],
            entries: vec![Emptied::No; table],
            empty_table: true,
            tiles_known: false,
            staging_known: false,
            change: 0,
            settled: Settled::default(),
            peaks: [0; TerrainPool::COUNT],
            refused: [0; TerrainPool::COUNT],
            stats: TerrainStats::default(),
        })
    }

    /// Takes a region's tile from its arrival: the same `RegionArrival` the client hands
    /// `Renderer::admit`, in the scene's turn. The tile is the handle whose ID is
    /// [`tile_asset`](crate::tile_asset) of the region; a set that holds none has no
    /// terrain, and the call then holds nothing and answers zero.
    ///
    /// The tile takes a tile slot and its table entry at once. Its samples are written
    /// to a staging slot, and the range flushed with `flush_buffer`, in this call where
    /// one is free, and otherwise in the first [`submitted`](Self::submitted) at which one
    /// is, in admission order; the provider keeps the handle until then and no longer.
    /// The first frame declared after that carries the tile, and draws it, but for the
    /// provider's first frame, which copies the empty table alone: a tile admitted before
    /// it is carried by the second.
    ///
    /// Returns the bytes the arrival queued for a frame to carry: the tile's samples
    /// and its entry.
    ///
    /// # Errors
    ///
    /// Each refusal is whole: after an error the terrain holds what it held, but for
    /// the counts. `ErrorKind::InvalidData` for a region already held, for a handle
    /// under the tile's ID that is not a loaded [`HeightTile`](crate::HeightTile), for a
    /// tile whose side is not the provider's, and for a tile on the cell of a region
    /// held. `ErrorKind::ResourceExhausted`, naming the first pool in
    /// [`TerrainPool::ALL`]'s order that could not hold the tile, with every such
    /// pool's `refused` counted. What the device returns for a write of the staging
    /// buffer.
    pub fn admit(&mut self, arrival: &RegionArrival<'_>) -> Result<u64> {
        self.begin();
        let taken = self.take(arrival);
        if taken.is_err() {
            self.stats.refused += 1;
        }
        self.note_peaks();
        taken
    }

    /// Lets a region's tile go, and says whether the region held one. Its tile slot and
    /// its table entry are free for the next arrival at once; the first frame declared
    /// after the call draws none of it; and what no frame had carried of it is dropped,
    /// with the handle. A region the terrain does not hold is no error: the client calls
    /// this for every region its renderer releases.
    pub fn release(&mut self, region: RegionId) -> bool {
        self.begin();
        let Some(index) = self.find(region) else { return false };
        let Some(held) = self.held[index].take() else { return false };
        match held.stage {
            Stage::Waiting(_) => self.waiting.retain(|&waiting| waiting as usize != index),
            Stage::Staged { slot, named } => {
                // A slot no frame named is free at once; one a frame named keeps its reads.
                self.slots[slot as usize].tile = None;
                if named {
                    self.entries[held.entry as usize] = Emptied::Owed;
                }
            }
            Stage::Carried => self.entries[held.entry as usize] = Emptied::Owed,
        }
        self.stats.released += 1;
        true
    }

    /// How far a held region's tile has got, or `None` for a region that holds none.
    #[must_use]
    pub fn region(&self, region: RegionId) -> Option<TileStatus> {
        let index = self.find(region)?;
        let held = self.held[index].as_ref()?;
        let pending = match held.stage {
            Stage::Carried => 0,
            Stage::Waiting(_) | Stage::Staged { .. } => self.fixed.tile_bytes + TILE_ENTRY,
        };
        Some(TileStatus { cell: held.cell, pending })
    }

    /// Ends the frame whose `geometry` was last called: the graph's submit returned
    /// `point` for it, the point the client hands `Renderer::submitted`. What that
    /// frame's copy carried is on the device for every frame after it, and each staging
    /// slot it read is free once `point` is reached.
    ///
    /// The call then reads which points have been reached (`Device::timeline_value`) and
    /// writes waiting tiles to the staging slots that came free, in admission order, each
    /// write followed by a `flush_buffer` of its range. With no `geometry` since the last
    /// frame ended it does that alone.
    pub fn submitted(&mut self, point: TimelinePoint) {
        self.begin();
        // Every slot a frame named since the last point is read by no submit once this one is
        // reached: a torn frame's and an unended one's are submits made before it.
        for slot in &mut self.slots {
            if slot.reads == Reads::Unended {
                slot.reads = Reads::At(point);
            }
        }
        if *self.declared.get_mut() != 0 {
            let settled = self.settled;
            if settled.empty_table {
                self.empty_table = false;
            } else {
                for held in self.held.iter_mut().flatten() {
                    if let Stage::Staged { slot, named: true } = held.stage {
                        self.slots[slot as usize].tile = None;
                        held.stage = Stage::Carried;
                        self.stats.carried += 1;
                    }
                }
                for entry in &mut self.entries {
                    if *entry == Emptied::Named {
                        *entry = Emptied::No;
                    }
                }
            }
            self.tiles_known |= settled.copy || settled.draw;
            self.staging_known |= settled.copy;
            *self.declared.get_mut() = 0;
        }
        self.refill();
        self.note_peaks();
    }

    /// Ends the frame whose `geometry` was last called as torn: it was not submitted,
    /// or its submit returned an error, as the client tells its renderer with
    /// `Renderer::torn`. With no `geometry` since the last frame ended it does nothing,
    /// as `Renderer::torn` does with no frame prepared: that frame is ended already, and
    /// the staging slots it named may hold other tiles' samples since.
    ///
    /// Otherwise everything that frame's copy was to carry is owed again, the empty
    /// table with it where the torn frame's copy was to carry it, and the next frame's
    /// copy is computed as any frame's is, from what the provider holds then, with every
    /// range the earlier frame's copy named owed again: a held tile's samples and entry
    /// again; a released tile's samples not at all; its entry as empty unless a tile the
    /// frame carries has taken it, which writes its own; so the call's regions stay
    /// disjoint. Each staging slot it named is held until the point of the next
    /// [`submitted`](Self::submitted) is reached, because a submit of the torn frame may
    /// still read it. That the next frame's copy writes after whatever ran of the torn
    /// frame's rests on the torn frame's copy and its geometry pass being in one submit,
    /// or on an execution dependency of the next frame's first import on the torn
    /// frame's work (`README.md`, "What the torn frame's rule rests on").
    pub fn torn(&mut self) {
        self.begin();
        let declared = self.declared.get_mut();
        if *declared == 0 {
            return;
        }
        // What the torn frame's copy was to carry is still owed, and each slot it named stays
        // `Unended` until the next point; the next frame imports both buffers from `Undefined`.
        *declared = 0;
        self.tiles_known = false;
        self.staging_known = false;
    }

    /// The terrain's memory by pool and by class. Reads counts the terrain keeps and
    /// calls no device.
    #[must_use]
    pub fn memory(&self) -> TerrainMemory {
        let held = self.held.iter().flatten().count() as u64;
        let staging = self.slots.iter().filter(|slot| !slot.is_free()).count() as u64;
        let table = u64::from(self.fixed.table) * u64::from(self.fixed.table);
        let capacities = [u64::from(self.fixed.capacity), table, u64::from(self.fixed.staging)];
        let used = [held, held, staging];
        let pools = core::array::from_fn(|index| PoolUse {
            capacity: capacities[index],
            used: used[index],
            peak: self.peaks[index],
            refused: self.refused[index],
        });
        TerrainMemory {
            pools,
            device_bytes: self.fixed.device_bytes,
            upload_bytes: self.fixed.upload_bytes,
        }
    }

    /// What the terrain did since it was made.
    #[must_use]
    pub fn stats(&self) -> TerrainStats {
        self.stats
    }
}

impl RenderFeature for Terrain {
    /// [`Terrain::LABEL`].
    fn label(&self) -> &str {
        Terrain::LABEL
    }

    /// Adds nothing: the terrain has no pass after the geometry pass.
    fn declare<'f>(&'f self, frame: &mut FrameDecl<'f>, view: &FeatureView) {
        let _ = (frame, view);
    }

    /// The terrain's part of the geometry pass (`README.md`, "What `geometry` adds").
    /// It reaches no device, takes no lock and waits for nothing.
    ///
    /// - Where a copy is owed, it imports the staging buffer and declares one copy pass,
    ///   whose recorder makes one `copy_buffer` call from the staging buffer to the tiles
    ///   buffer, since the graph refuses a second call of a pass into a destination it
    ///   wrote. In any frame whose copy owes the empty table, which is the provider's
    ///   first and any frame after one torn or ended by neither call whose copy was to
    ///   carry it, the call copies the whole empty table alone, and the tiles owed wait
    ///   for the next frame. Otherwise it copies, in disjoint ranges, each tile's samples
    ///   and entry that the frame carries, and as empty each entry a release emptied
    ///   since a frame last carried it, unless a tile the frame carries has taken it,
    ///   which writes its own. The pass is before the geometry pass in graph order.
    /// - Where a tile is on the device once that copy has run, it imports the tiles
    ///   buffer, names it with `BufferAccess::Read`, and gives a recorder that binds the
    ///   pipeline, pushes the block and makes one draw,
    ///   `draw(0..clipmap::VERTICES, 0..1)`.
    /// - It stores the declared word, by which [`Terrain::submitted`] knows what the
    ///   frame carried.
    ///
    /// A terrain that holds no tile and owes no copy adds nothing to the frame. A call
    /// made while the frame of the call before it is ended by neither
    /// [`Terrain::submitted`] nor [`Terrain::torn`] ends that frame, and owes again
    /// everything its copy was to carry, the empty table with it where that copy was to
    /// carry it: the next frame's copy is computed as any frame's is, from what the
    /// provider holds then, with every range the earlier frame's copy named owed again:
    /// a held tile's samples and entry again; a released tile's samples not at all; its
    /// entry as empty unless a tile the frame carries has taken it, which writes its own;
    /// so the call's regions stay disjoint. The staging slots both frames named are held
    /// until the point given to a later [`Terrain::submitted`] is reached.
    fn geometry<'f>(
        &'f self,
        frame: &mut FrameDecl<'f>,
        view: &FeatureView,
        draws: &mut GeometryDraws<'f>,
    ) {
        let unended = self.declared.load(Ordering::Relaxed) != 0;
        self.declared.store(self.change + 1, Ordering::Relaxed);
        let shape = self.shape();
        let import = |frame: &mut FrameDecl<'f>, label, buffer, state, known: bool| {
            // From `Undefined` in the first frame that names the buffer and after a frame torn
            // or ended by neither call, which keeps its bytes on the one queue it is used on.
            let initial = if known && !unended { state } else { BufferState::Undefined };
            frame.import_buffer(&BufferImport {
                label,
                buffer,
                sharing: Sharing::Exclusive,
                initial: on_graphics(initial),
                last: on_graphics(state),
                ready: None,
            })
        };
        let mut tiles = None;
        if shape.copy {
            let made = &self.made;
            let staging = import(
                frame,
                STAGING_LABEL,
                made.staging,
                BufferState::CopySource,
                self.staging_known,
            );
            let destination =
                import(frame, TILES_LABEL, made.tiles, BufferState::ShaderRead, self.tiles_known);
            tiles = Some(destination);
            let regions = self.regions();
            let pass = CopyPassDecl {
                label: COPY_LABEL,
                image_sources: &[],
                image_destinations: &[],
                buffer_sources: &[staging],
                buffer_destinations: &[destination],
            };
            frame.copy_pass(&pass, move |recorder| {
                recorder.copy_buffer(staging, destination, &regions);
            });
        }
        if shape.draw {
            let tiles = match tiles {
                Some(tiles) => tiles,
                None => import(
                    frame,
                    TILES_LABEL,
                    self.made.tiles,
                    BufferState::ShaderRead,
                    self.tiles_known,
                ),
            };
            draws.buffer(BufferUse { buffer: tiles, access: BufferAccess::Read });
            let (pipeline, camera, tail) = (self.made.pipeline, view.camera, self.fixed.tail);
            draws.record(move |recorder| {
                recorder.bind_pipeline(pipeline);
                recorder.push_address(0, camera, 0);
                recorder.push_address(8, tiles, 0);
                recorder.push_bytes(TerrainPush::TAIL, &tail);
                recorder.draw(0..clipmap::VERTICES, 0..1);
            });
        }
    }
}

impl Drop for Terrain {
    /// Destroys the buffers and the pipeline, and waits for nothing: the caller drops a
    /// terrain, with the renderer that owns it, once no submit that reads its buffers
    /// is pending, as it drops the renderer.
    fn drop(&mut self) {
        let made = &self.made;
        // A terrain is dropped once no submit that reads its buffers is pending, so none of
        // these is refused; an error on a lost device leaves nothing to release.
        let _ = self.device.destroy_graphics_pipeline(made.pipeline);
        let _ = self.device.destroy_buffer(made.staging);
        let _ = self.device.destroy_buffer(made.tiles);
    }
}

/// The tiles buffer's label.
const TILES_LABEL: &str = "terrain tiles";

/// The staging buffer's label.
const STAGING_LABEL: &str = "terrain staging";

/// The copy pass's label.
const COPY_LABEL: &str = "terrain copy";

/// An entry's bytes, as a byte count.
const TILE_ENTRY: u64 = TileEntry::BYTES as u64;

/// What a description fixes for the provider's life, checked.
#[derive(Clone, Copy, Debug)]
struct Fixed {
    side: u32,
    capacity: u32,
    table: u32,
    staging: u32,
    tile_bytes: u64,
    device_bytes: u64,
    upload_bytes: u64,
    /// The push block's bytes from `TerrainPush::TAIL` on.
    tail: [u8; (TerrainPush::BYTES - TerrainPush::TAIL) as usize],
}

impl Fixed {
    /// The description's numbers, each refused as `Terrain::new` says, in its order.
    fn of(desc: &TerrainDesc<'_>) -> Result<Self> {
        let field = |name: &str, what: &dyn core::fmt::Display| {
            Error::new(ErrorKind::InvalidData, format!("the terrain's `{name}`: {what}"))
        };
        if let Err(error) = region_side(Scalar::from_u32(desc.side)) {
            return Err(field("side", &error.message()));
        }
        if desc.capacity == 0 {
            return Err(field("capacity", &"zero"));
        }
        if desc.table == 0 || !desc.table.is_power_of_two() || desc.table > Terrain::TABLE_MAX {
            let what = format!("{}, not a power of two up to {}", desc.table, Terrain::TABLE_MAX);
            return Err(field("table", &what));
        }
        if desc.staging == 0 || desc.staging > desc.capacity {
            let what = format!("{}, not from one to the capacity, {}", desc.staging, desc.capacity);
            return Err(field("staging", &what));
        }
        let device_bytes = desc.device_bytes();
        if device_bytes >= 1 << 32 {
            return Err(field(
                "capacity",
                &format!("a tiles buffer of {device_bytes} bytes, 4 GiB or more"),
            ));
        }
        let surface = desc.surface;
        let unit = |value: f32| (0.0..=1.0).contains(&value);
        if !surface.base_colour.into_iter().all(unit) {
            return Err(field(
                "surface.base_colour",
                &format!("{:?}, not from zero to one", surface.base_colour),
            ));
        }
        if !unit(surface.roughness) {
            return Err(field(
                "surface.roughness",
                &format!("{}, not from zero to one", surface.roughness),
            ));
        }
        let push = TerrainPush {
            view: 0,
            tiles: 0,
            base_colour: surface.base_colour,
            roughness: surface.roughness,
            side: desc.side,
            table: desc.table,
        };
        Ok(Self {
            side: desc.side,
            capacity: desc.capacity,
            table: desc.table,
            staging: desc.staging,
            tile_bytes: desc.tile_bytes(),
            device_bytes,
            upload_bytes: desc.upload_bytes(),
            tail: push.tail(),
        })
    }

    /// The table's bytes, at the start of both buffers.
    const fn table_bytes(&self) -> u64 {
        TILE_ENTRY * self.table as u64 * self.table as u64
    }

    /// Where staging slot `slot` begins in the staging buffer, and its length: an entry and
    /// a tile's samples.
    const fn staging_slot(&self, slot: u32) -> (u64, u64) {
        let len = TILE_ENTRY + self.tile_bytes;
        (self.table_bytes() + slot as u64 * len, len)
    }

    /// Where tile slot `tile` begins in the tiles buffer, in bytes.
    const fn tile_slot(&self, tile: u32) -> u64 {
        self.table_bytes() + tile as u64 * self.tile_bytes
    }
}

/// Holds one stage to its row of "The stages": its kind, its push block, no heap, no
/// constant, and its `inputs` and `outputs`.
fn hold(name: &str, shader: &CookedShader, stage: ShaderStage, outputs: u32) -> Result<()> {
    let refuse = |column: &str, what: String| {
        let message = format!("the terrain's {name} stage's {column}: {what}");
        Err(Error::new(ErrorKind::InvalidData, message))
    };
    if shader.stage != stage {
        return refuse("stage", format!("{:?}, not {stage:?}", shader.stage));
    }
    if shader.push_bytes != TerrainPush::BYTES {
        return refuse(
            "push block",
            format!("{} bytes, not {}", shader.push_bytes, TerrainPush::BYTES),
        );
    }
    if shader.heap.is_some() {
        return refuse("heap", "the terrain uses none".to_owned());
    }
    if let Some(slot) = shader.constants.first() {
        return refuse("constants", format!("id {} is not named: the terrain has none", slot.id));
    }
    if shader.inputs != 0 {
        return refuse("inputs", format!("{:#b}, not 0b0", shader.inputs));
    }
    if shader.outputs != outputs {
        return refuse("outputs", format!("{:#b}, not {outputs:#b}", shader.outputs));
    }
    Ok(())
}

/// The two buffers and the pipeline.
#[derive(Clone, Copy, Debug)]
struct Made {
    tiles: BufferHandle,
    staging: BufferHandle,
    pipeline: GraphicsPipelineHandle,
}

impl Made {
    /// The tiles buffer, the staging buffer with its empty table written and flushed, and
    /// the pipeline. On an error nothing is left made.
    fn new(device: &dyn Device, desc: &TerrainDesc<'_>, fixed: &Fixed) -> Result<Self> {
        let buffer = |label, size, usage, memory| {
            device.create_buffer(&BufferDesc {
                label,
                size,
                usage,
                memory,
                sharing: Sharing::Exclusive,
            })
        };
        let usage = BufferUsage::DEVICE_ADDRESS.union(BufferUsage::COPY_DESTINATION);
        let tiles = buffer(TILES_LABEL, fixed.device_bytes, usage, MemoryClass::Device)?;
        let staging = buffer(
            STAGING_LABEL,
            fixed.upload_bytes,
            BufferUsage::COPY_SOURCE,
            MemoryClass::Upload,
        );
        let staging = match staging {
            Ok(staging) => staging,
            Err(error) => {
                // A buffer no submit has used is destroyed without refusal.
                let _ = device.destroy_buffer(tiles);
                return Err(error);
            }
        };
        let pipeline = Self::empty_table(device, staging, fixed).and_then(|()| {
            let colour = ColourTargets::of(PassType::GBuffer, desc.lit);
            let stage = |shader| StageDesc { shader, constants: &[] };
            device.create_graphics_pipeline(&GraphicsPipelineDesc {
                label: Terrain::LABEL,
                vertex: stage(desc.stages.vertex),
                fragment: Some(stage(desc.stages.fragment)),
                colour: colour.as_slice(),
                depth: Some(PassType::GBuffer.depth()),
                cull: Cull::Back,
            })
        });
        match pipeline {
            Ok(pipeline) => Ok(Self { tiles, staging, pipeline }),
            Err(error) => {
                let _ = device.destroy_buffer(staging);
                let _ = device.destroy_buffer(tiles);
                Err(error)
            }
        }
    }

    /// Writes the staging buffer's table of empty entries, and flushes it.
    fn empty_table(device: &dyn Device, staging: BufferHandle, fixed: &Fixed) -> Result<()> {
        let len = fixed.table_bytes();
        let none = TileEntry::NONE.to_bytes();
        device.write_buffer(staging, 0, len, &mut |out| {
            for entry in out.as_chunks_mut::<{ TileEntry::BYTES as usize }>().0 {
                *entry = none;
            }
        })?;
        device.flush_buffer(staging, 0, len)
    }
}

/// A tile held.
#[derive(Debug)]
struct Held {
    region: RegionId,
    cell: [i32; 2],
    /// Its table entry's index.
    entry: u32,
    stage: Stage,
}

/// How far a held tile has got.
#[derive(Debug)]
enum Stage {
    /// Its samples wait for a staging slot; the handle is kept until they are written.
    Waiting(AssetHandle<HeightTile>),
    /// Its entry and samples are in staging slot `slot`. `named` once a declared frame's
    /// copy named the slot: from then its entry may be on the device.
    Staged { slot: u32, named: bool },
    /// A submitted frame carried it.
    Carried,
}

/// A staging slot.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// The tile slot whose samples it holds, until a submitted frame carries them.
    tile: Option<u32>,
    reads: Reads,
}

impl Slot {
    /// Whether a write may take it: it holds no tile's samples and no submit may read it.
    fn is_free(&self) -> bool {
        self.tile.is_none() && self.reads == Reads::Free
    }
}

/// What may read a staging slot on the device.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reads {
    /// Nothing.
    Free,
    /// A frame declared and not yet followed by a `submitted`, whose point is not known.
    Unended,
    /// Submits that are complete once the point is reached.
    At(TimelinePoint),
}

/// A table entry's emptying by a release.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Emptied {
    /// Nothing owed: the device's entry is what the provider last carried.
    No,
    /// A release emptied it since a frame last carried it.
    Owed,
    /// As `Owed`, and the frame of the settled word named it.
    Named,
}

/// What the frame of a declared word named.
#[derive(Clone, Copy, Default, Debug)]
struct Settled {
    word: u64,
    /// Its copy was the empty table's alone.
    empty_table: bool,
    copy: bool,
    draw: bool,
}

/// The terrain's part of a frame.
#[derive(Clone, Copy, Debug)]
struct Shape {
    copy: bool,
    draw: bool,
}

/// A state on the graphics queue: both passes of the terrain are the graphics role's.
const fn on_graphics(state: BufferState) -> StateOn<BufferState> {
    StateOn { state, queue: QueueRole::Graphics }
}

impl Terrain {
    /// The head of every call through `&mut`: settles the frame of the declared word, if
    /// a `geometry` stored one since the last call, then counts the call.
    fn begin(&mut self) {
        let word = *self.declared.get_mut();
        if word != 0 && word != self.settled.word {
            let shape = self.shape();
            if shape.copy && !self.empty_table {
                for held in self.held.iter_mut().flatten() {
                    if let Stage::Staged { slot, named } = &mut held.stage {
                        *named = true;
                        self.slots[*slot as usize].reads = Reads::Unended;
                    }
                }
                for entry in &mut self.entries {
                    if *entry == Emptied::Owed {
                        *entry = Emptied::Named;
                    }
                }
            }
            let empty_table = shape.copy && self.empty_table;
            self.settled = Settled { word, empty_table, copy: shape.copy, draw: shape.draw };
        }
        self.change += 1;
    }

    /// The part of a frame declared now: a copy where the empty table, a staged tile or an
    /// emptied entry is owed; a draw where a tile is on the device once that copy has run.
    fn shape(&self) -> Shape {
        let staged = |held: &Held| matches!(held.stage, Stage::Staged { .. });
        let copy = self.empty_table
            || self.held.iter().flatten().any(staged)
            || self.entries.iter().any(|&entry| entry != Emptied::No);
        let drawn = |held: &Held| !matches!(held.stage, Stage::Waiting(_));
        let draw = !self.empty_table && self.held.iter().flatten().any(drawn);
        Shape { copy, draw }
    }

    /// The copy's regions, disjoint in the tiles buffer: the whole empty table alone where
    /// it is owed; otherwise each staged tile's entry and samples, by tile slot, then each
    /// emptied entry no staged tile has taken, by index.
    fn regions(&self) -> Vec<BufferCopy> {
        let fixed = &self.fixed;
        if self.empty_table {
            let size = fixed.table_bytes();
            return vec![BufferCopy { source_offset: 0, destination_offset: 0, size }];
        }
        let mut regions = Vec::new();
        let mut taken = Vec::new();
        for (tile, held) in (0..).zip(&self.held) {
            let Some(Held { entry, stage: Stage::Staged { slot, .. }, .. }) = held else {
                continue;
            };
            let (source, _) = fixed.staging_slot(*slot);
            let at = TILE_ENTRY * u64::from(*entry);
            regions.push(BufferCopy {
                source_offset: source,
                destination_offset: at,
                size: TILE_ENTRY,
            });
            let samples = BufferCopy {
                source_offset: source + TILE_ENTRY,
                destination_offset: fixed.tile_slot(tile),
                size: fixed.tile_bytes,
            };
            regions.push(samples);
            taken.push(*entry);
        }
        for (entry, emptied) in (0..).zip(&self.entries) {
            if *emptied != Emptied::No && !taken.contains(&entry) {
                let at = TILE_ENTRY * u64::from(entry);
                regions.push(BufferCopy {
                    source_offset: at,
                    destination_offset: at,
                    size: TILE_ENTRY,
                });
            }
        }
        regions
    }

    /// The tile slot of a held region.
    fn find(&self, region: RegionId) -> Option<usize> {
        self.held.iter().position(|held| held.as_ref().is_some_and(|held| held.region == region))
    }

    /// The first free staging slot.
    fn free_slot(&self) -> Option<u32> {
        (0..).zip(&self.slots).find_map(|(index, slot)| slot.is_free().then_some(index))
    }

    /// `admit`'s body, whose error the caller counts.
    fn take(&mut self, arrival: &RegionArrival<'_>) -> Result<u64> {
        let region = arrival.region;
        let invalid = |message: String| Error::new(ErrorKind::InvalidData, message);
        if self.find(region).is_some() {
            return Err(invalid(format!("the terrain holds {region:?} already")));
        }
        let id = tile_asset(region).id();
        let Some(handle) = arrival.assets.iter().find(|handle| handle.id() == id) else {
            return Ok(0);
        };
        let tile = handle.clone().downcast::<HeightTile>().map_err(|failure| {
            invalid(format!("{region:?}'s tile is not a loaded height tile: {failure}"))
        })?;
        if tile.side() != self.fixed.side {
            let (side, want) = (tile.side(), self.fixed.side);
            return Err(invalid(format!("{region:?}'s tile has side {side}, not {want}")));
        }
        let cell = tile.cell();
        if self.held.iter().flatten().any(|held| held.cell == cell) {
            return Err(invalid(format!(
                "{region:?}'s tile is on the cell {cell:?} of a region held"
            )));
        }
        let entry = TileEntry::index(cell, self.fixed.table);
        let free = self.held.iter().position(Option::is_none);
        let shared = self.held.iter().flatten().any(|held| held.entry == entry);
        let exhausted = |pool: TerrainPool| {
            let message = format!("the terrain's pool {pool:?} cannot hold {region:?}'s tile");
            Error::new(ErrorKind::ResourceExhausted, message)
        };
        let Some(index) = free else {
            self.refused[TerrainPool::Tiles.index()] += 1;
            if shared {
                self.refused[TerrainPool::Table.index()] += 1;
            }
            return Err(exhausted(TerrainPool::Tiles));
        };
        if shared {
            self.refused[TerrainPool::Table.index()] += 1;
            return Err(exhausted(TerrainPool::Table));
        }
        let tile_slot = index as u32;
        // A tile is staged at once only where none waits before it: slots are taken in
        // admission order.
        let slot = if self.waiting.is_empty() { self.free_slot() } else { None };
        let stage = match slot {
            Some(slot) => {
                self.write_slot(slot, tile_slot, &tile)?;
                self.slots[slot as usize].tile = Some(tile_slot);
                Stage::Staged { slot, named: false }
            }
            None => {
                self.waiting.push_back(tile_slot);
                self.stats.waited += 1;
                Stage::Waiting(tile)
            }
        };
        self.held[index] = Some(Held { region, cell, entry, stage });
        self.stats.admitted += 1;
        Ok(self.fixed.tile_bytes + TILE_ENTRY)
    }

    /// Writes tile slot `tile_slot`'s entry and `tile`'s samples to staging slot `slot`,
    /// and flushes the range.
    fn write_slot(&self, slot: u32, tile_slot: u32, tile: &HeightTile) -> Result<()> {
        let (offset, len) = self.fixed.staging_slot(slot);
        let words = self.fixed.tile_slot(tile_slot) / 4;
        let first = u32::try_from(words).expect("a word index below 2^30: `new` holds it");
        let entry = TileEntry { cell: tile.cell(), first, reserved: 0 }.to_bytes();
        let samples = tile.samples();
        self.device.write_buffer(self.made.staging, offset, len, &mut |out| {
            let (head, rest) = out.split_at_mut(entry.len());
            head.copy_from_slice(&entry);
            for (bytes, sample) in rest.as_chunks_mut::<4>().0.iter_mut().zip(samples) {
                *bytes = sample.to_le_bytes();
            }
        })?;
        self.device.flush_buffer(self.made.staging, offset, len)
    }

    /// Frees each staging slot whose point is reached, then writes waiting tiles to the
    /// free slots, in admission order. A write the device refuses leaves its tile waiting
    /// for the next `submitted`.
    fn refill(&mut self) {
        for slot in &mut self.slots {
            if let Reads::At(point) = slot.reads {
                let reached = self.device.timeline_value(point.timeline);
                if reached.is_ok_and(|value| value >= point.value) {
                    slot.reads = Reads::Free;
                }
            }
        }
        while let Some(&tile_slot) = self.waiting.front() {
            let Some(slot) = self.free_slot() else { return };
            let Some(held) = &self.held[tile_slot as usize] else { return };
            let Stage::Waiting(tile) = &held.stage else { return };
            if self.write_slot(slot, tile_slot, tile).is_err() {
                return;
            }
            self.waiting.pop_front();
            self.slots[slot as usize].tile = Some(tile_slot);
            if let Some(held) = &mut self.held[tile_slot as usize] {
                held.stage = Stage::Staged { slot, named: false };
            }
        }
    }

    /// Raises each pool's peak to its use.
    fn note_peaks(&mut self) {
        let used = self.memory().pools.map(|pool| pool.used);
        for (peak, used) in self.peaks.iter_mut().zip(used) {
            *peak = (*peak).max(used);
        }
    }
}
