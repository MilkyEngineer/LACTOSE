//! The provider (`README.md`, "The provider"): the terrain as a `RenderFeature` the client
//! registers with its renderer, what it is made with, a region's arrival at it and
//! departure from it, the end of a frame, and its memory by pool.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use lactose_core::Result;
use lactose_ecs::RegionId;
use lactose_renderer::graph::FrameDecl;
use lactose_renderer::{
    FeatureView, GeometryDraws, PoolUse, RegionArrival, RenderFeature, StagePair,
};
use lactose_rhi_api::{Device, Format, TimelinePoint};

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
        todo!()
    }

    /// The bytes of the tiles buffer, `MemoryClass::Device` with the usages
    /// `DEVICE_ADDRESS | COPY_DESTINATION`: the table's `16 * table * table`, then
    /// [`tile_bytes`](Self::tile_bytes) for each of `capacity` tiles. What a budget counts
    /// for a description, with no device. [`Terrain::new`] refuses a description where it
    /// is 2^32 or more.
    #[must_use]
    pub const fn device_bytes(&self) -> u64 {
        todo!()
    }

    /// The bytes of the staging buffer, `MemoryClass::Upload` with the usage
    /// `COPY_SOURCE`: a table of empty entries, `16 * table * table`, which stays as it
    /// was written, then for each of `staging` slots an entry and a tile's samples.
    #[must_use]
    pub const fn upload_bytes(&self) -> u64 {
        todo!()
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
        todo!()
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
        todo!()
    }

    /// Lets a region's tile go, and says whether the region held one. Its tile slot and
    /// its table entry are free for the next arrival at once; the first frame declared
    /// after the call draws none of it; and what no frame had carried of it is dropped,
    /// with the handle. A region the terrain does not hold is no error: the client calls
    /// this for every region its renderer releases.
    pub fn release(&mut self, region: RegionId) -> bool {
        todo!()
    }

    /// How far a held region's tile has got, or `None` for a region that holds none.
    #[must_use]
    pub fn region(&self, region: RegionId) -> Option<TileStatus> {
        todo!()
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
        todo!()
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
        todo!()
    }

    /// The terrain's memory by pool and by class. Reads counts the terrain keeps and
    /// calls no device.
    #[must_use]
    pub fn memory(&self) -> TerrainMemory {
        todo!()
    }

    /// What the terrain did since it was made.
    #[must_use]
    pub fn stats(&self) -> TerrainStats {
        todo!()
    }
}

impl RenderFeature for Terrain {
    /// [`Terrain::LABEL`].
    fn label(&self) -> &str {
        todo!()
    }

    /// Adds nothing: the terrain has no pass after the geometry pass.
    fn declare<'f>(&'f self, frame: &mut FrameDecl<'f>, view: &FeatureView) {
        todo!()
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
        todo!()
    }
}

impl Drop for Terrain {
    /// Destroys the buffers and the pipeline, and waits for nothing: the caller drops a
    /// terrain, with the renderer that owns it, once no submit that reads its buffers
    /// is pending, as it drops the renderer.
    fn drop(&mut self) {
        todo!()
    }
}
