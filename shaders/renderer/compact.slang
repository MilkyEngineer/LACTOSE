// `lactose-renderer`'s compaction: one workgroup for each placed entry, one invocation for each
// of its cluster's triangles, which writes the triangle's three indices, `DrawEntry::index`,
// into its pipeline's range of the compacted buffer (the README, "The cull's outputs"). A
// triangle at or past its range's capacity is not written, so nothing is written past a
// range's end.
import lactose.renderer;

// `COMPACT_PUSH_BYTES`, 56 bytes. An entry-point parameter, never a global, so that Metal takes
// it at `[[buffer(0)]]` (the README, "Metal's buffer index").
struct CompactPush
{
    DrawEntry* entries;
    ClusterRecord* clusters;
    // The index pool as words: local index `i` is byte `i & 3` of word `i >> 2`.
    uint* indices;
    PipelineRange* ranges;
    uint* compacted;
    uint* counters;
    // The entry table's capacity, `E`.
    uint capacity;
    uint zero;
};

// `CLUSTER_TRIANGLES`.
[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID, uniform CompactPush push)
{
    uint entry = group.y * COMPACT_ROW + group.x;
    if (entry >= min(push.counters[COUNTS_ENTRIES], push.capacity))
        return;
    DrawEntry drawn = push.entries[entry];
    ClusterRecord cluster = push.clusters[drawn.cluster];
    PipelineRange range = push.ranges[cluster.pipeline];
    uint t = local.x;
    if (t >= cluster.triangles || drawn.first_triangle + t >= range.capacity)
        return;
    uint first = range.first_index + 3 * (drawn.first_triangle + t);
    for (uint corner = 0; corner < 3; corner++)
    {
        uint i = cluster.index_first + 3 * t + corner;
        uint vertex = (push.indices[i >> 2] >> (8 * (i & 3))) & 0xff;
        // `DrawEntry::index`: the vertex is the local index's low seven bits.
        push.compacted[first + corner] = (entry << INDEX_VERTEX_BITS) | (vertex & 127);
    }
}
