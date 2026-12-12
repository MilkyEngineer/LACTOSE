// `lactose-renderer`'s finish: the cull pass's last dispatch, one invocation, which writes the
// arguments from the counters: `CullCounts::compaction` and, for each pipeline,
// `CullCounts::arguments`. A transcription of the two.
import lactose.renderer;

// `FINISH_PUSH_BYTES`, 32 bytes. An entry-point parameter, never a global, so that Metal takes
// it at `[[buffer(0)]]` (the README, "Metal's buffer index").
struct FinishPush
{
    uint* counters;
    PipelineRange* ranges;
    // The arguments, as words: the compaction's three counts and a zero, then five words for
    // each pipeline's `IndexedIndirectArgs`.
    uint* arguments;
    // The entry table's capacity, `E`.
    uint capacity;
    uint zero;
};

[shader("compute")]
[numthreads(1, 1, 1)]
void cs_main(uniform FinishPush push)
{
    // `CullCounts::placed`.
    uint placed = min(push.counters[COUNTS_ENTRIES], push.capacity);
    uint rows = placed / COMPACT_ROW + (placed % COMPACT_ROW != 0 ? 1u : 0u);
    push.arguments[0] = COMPACT_ROW;
    push.arguments[1] = max(rows, 1u);
    push.arguments[2] = 1;
    push.arguments[3] = 0;
    for (uint p = 0; p < PIPELINES; p++)
    {
        PipelineRange range = push.ranges[p];
        // `CullCounts::drawn`: at most the capacity, three times which is within `u32`.
        uint drawn = min(push.counters[COUNTS_RESERVED + p], range.capacity);
        uint at = 4 + 5 * p;
        push.arguments[at] = 3 * drawn;
        push.arguments[at + 1] = 1;
        push.arguments[at + 2] = range.first_index;
        push.arguments[at + 3] = 0;
        push.arguments[at + 4] = 0;
    }
}
