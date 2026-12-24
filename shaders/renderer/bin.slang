// `lactose-renderer`'s binning: one invocation for each bin of the table, which walks the frame's
// records in order, tests each by `LightRecord::bins`, writes the index of each light listed
// while fewer than `LightBin::LIGHTS` are, and writes the count of all listed (the README, "The
// bins"). No two invocations write one word of the table. A bin that lists more than
// `LightBin::LIGHTS` adds one, atomically, to the frame's count of such bins, the pass's one
// word that two invocations reach; nothing here reads it, so its order is free.
import lactose.renderer;
import lactose.light;

// `BIN_PUSH_BYTES`, 32 bytes. An entry-point parameter, never a global, so that Metal takes it
// at `[[buffer(0)]]` (the README, "Metal's buffer index").
struct BinPush
{
    // The latched view, the camera buffer's first `ViewData::BYTES`.
    ViewData* view;
    // The region's light buffer: the header, then the records.
    LightHeader* lights;
    // The bin table, written.
    LightBin* bins;
    // The cull's counters, `CullCounts`, of which this adds to `COUNTS_BINS_OVERFLOWED` alone.
    uint* counters;
};

// `CELL_SIZE_CONSTANT`: the cell size in metres, which the renderer sets to
// `RenderPosition::CELL_SIZE`.
[[vk::constant_id(0)]] const float cell_size = 0.0;

// `BIN_GROUP` invocations, one a bin: the dispatch's 216 groups are the table's 13,824 bins.
[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID, uniform BinPush push)
{
    uint bin = id.x;
    if (bin >= BIN_COUNT)
        return;
    ViewData view = push.view[0];
    uint count = push.lights[0].count;
    LightRecord* records = light_records(push.lights);
    uint listed = 0;
    for (uint at = 0; at < count; at++)
    {
        if (!light_bins(records[at], view, bin, cell_size))
            continue;
        if (listed < BIN_LIGHTS)
            push.bins[bin].lights[listed] = at;
        listed++;
    }
    if (listed > BIN_LIGHTS)
    {
        // The result is consumed, as `cull.slang` says.
        uint seen = 0;
        InterlockedAdd(push.counters[COUNTS_BINS_OVERFLOWED], 1u, seen);
        listed += seen & 0u;
    }
    push.bins[bin].count = listed;
}
