// `lactose-renderer`'s cull: one invocation for each slot of a dispatch, which decides by
// `ViewData::cull`'s rule whether the slot's instance is drawn and at which level, and a
// workgroup that places what its invocations drew (the README, "The cull" and "The cull's
// outputs"). The rule is a transcription of `ViewData::cull`, in 32-bit floats, sums left to
// right.
//
// The group's sums are in workgroup-shared memory and its adds to the counters are atomic, one
// for the group's entries and one for each pipeline its invocations' levels have parts in. No
// subgroup operation is used (decision 5.6). Every atomic's result is consumed: Slang 2026.20
// binds a discarded one, in its MSL, to a variable nothing reads, which the cook's `metal
// -Werror` refuses; a count's result is consumed as `seen & 0`.
import lactose.renderer;

// `CULL_PUSH_BYTES`, 64 bytes. An entry-point parameter, never a global, so that Metal takes it
// at `[[buffer(0)]]` (the README, "Metal's buffer index").
struct CullPush
{
    ViewData* view;
    InstancePlace* places;
    TableRecord* meshes;
    ClusterRecord* clusters;
    uint* counters;
    DrawEntry* entries;
    // The dispatch's first slot and its slot count.
    uint first;
    uint count;
    float fraction;
    // The entry table's capacity, `E`.
    uint capacity;
};

// `CULL_GROUP`.
static const uint GROUP = 64;

// One word for each invocation: the demands, then each pipeline's placed triangles, each
// summed in turn.
groupshared uint sums[GROUP];
// The group's base, as the last invocation's add returned it.
groupshared uint base[1];
// One word for each invocation: the pipelines' set, an OR over the group, written once. Not
// `sums`: Slang 2026.20's MSL moves a read of workgroup memory past the barrier that follows
// it (its SPIR-V keeps the order), so on native Metal the set's read could follow the next
// sum's write to `sums[0]`, and an invocation that read that sum took other pipelines than
// its group's, leaving its entries unwritten. Each word the group reads after a barrier is
// one no later code writes, or one the next write reaches only through another barrier.
groupshared uint pipeline_set[GROUP];

// The inclusive sum of `value` over the invocations up to `lane`, in invocation order; every
// invocation of the group calls it.
uint inclusive_sum(uint lane, uint value)
{
    sums[lane] = value;
    GroupMemoryBarrierWithGroupSync();
    for (uint offset = 1; offset < GROUP; offset <<= 1)
    {
        uint own = sums[lane];
        uint before = lane >= offset ? sums[lane - offset] : 0u;
        GroupMemoryBarrierWithGroupSync();
        sums[lane] = own + before;
        GroupMemoryBarrierWithGroupSync();
    }
    return sums[lane];
}

// The group's add of `sums[GROUP - 1]` to `counters[word]`, made by the last invocation where
// the sum is not zero: the counter as it was before, to every invocation. Called after
// `inclusive_sum` by every invocation of the group.
uint group_add(uint lane, uint* counters, uint word)
{
    if (lane == GROUP - 1)
    {
        uint total = sums[GROUP - 1];
        uint before = 0;
        if (total > 0)
            InterlockedAdd(counters[word], total, before);
        base[0] = before;
    }
    GroupMemoryBarrierWithGroupSync();
    uint before = base[0];
    // `sums` and `base` are reused after.
    GroupMemoryBarrierWithGroupSync();
    return before;
}

[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID, uint3 local : SV_GroupThreadID, uniform CullPush push)
{
    uint lane = local.x;
    uint slot = push.first + id.x;
    // No invocation returns early: each takes part in every barrier of its group.
    bool drawn = false;
    InstancePlace* place = push.places + slot;
    // Of the mesh: whether it has bones, and its first vertex. Of the level drawn: its first
    // part, its parts and its clusters.
    bool skinned = false;
    uint mesh_vertex_first = 0;
    uint part_first = 0;
    uint parts = 0;
    uint clusters_drawn = 0;
    bool held = false;
    if (id.x < push.count)
        held = (place.flags & LIVE) != 0 && place.mesh != NO_MESH;
    if (held)
    {
        uint mesh_at = place.mesh;
        TableRecord mesh = push.meshes[mesh_at];
        skinned = (mesh.words[2] & SKINNED) != 0;
        mesh_vertex_first = mesh.words[3];
        if (!skinned || place.skin != NO_SKIN)
        {
            ViewData* view = push.view;
            float3 c = centre(place, push.fraction, view.camera.cell, CELL_SIZE);
            float r = asfloat(mesh.words[0]) * place.scale;
            float t0 = c.x - view.eye[0];
            float t1 = c.y - view.eye[1];
            float t2 = c.z - view.eye[2];
            float d2 = t0 * t0 + t1 * t1 + t2 * t2;
            bool inside = !(d2 > view.range * view.range);
            for (uint plane = 0; plane < 6; plane++)
            {
                uint at = 4 * plane;
                float n0 = view.planes[at];
                float n1 = view.planes[at + 1];
                float n2 = view.planes[at + 2];
                float d = view.planes[at + 3];
                if (n0 * c.x + n1 * c.y + n2 * c.z + d < -r)
                    inside = false;
            }
            if (inside)
            {
                float s = r * view.lod_scale;
                float size = s * s;
                for (uint i = 0; i < mesh.words[1]; i++)
                {
                    TableRecord candidate = push.meshes[mesh_at + 1 + i];
                    float switch_size = asfloat(candidate.words[0]);
                    if (size >= switch_size * switch_size * d2)
                    {
                        part_first = candidate.words[1];
                        parts = candidate.words[2];
                        clusters_drawn = candidate.words[3];
                        drawn = true;
                        break;
                    }
                }
            }
        }
    }

    // The entries: each invocation's demand is its level's clusters, summed in invocation
    // order, and the group's sum added once.
    uint demand = 0;
    if (drawn)
    {
        uint seen = 0;
        InterlockedAdd(push.counters[COUNTS_INSTANCES], 1u, seen);
        demand = clusters_drawn + (seen & 0u);
    }
    uint through = inclusive_sum(lane, demand);
    uint first_entry = group_add(lane, push.counters, COUNTS_ENTRIES) + through - demand;

    // The pipelines the group's levels have parts in, as bits: an OR over the group.
    uint pipelines = 0;
    for (uint j = 0; j < parts; j++)
        pipelines |= 1u << push.meshes[part_first + j].words[0];
    pipeline_set[lane] = pipelines;
    GroupMemoryBarrierWithGroupSync();
    for (uint width = GROUP / 2; width > 0; width >>= 1)
    {
        if (lane < width)
            pipeline_set[lane] = pipeline_set[lane] | pipeline_set[lane + width];
        GroupMemoryBarrierWithGroupSync();
    }
    uint set = pipeline_set[0];

    // Each pipeline of the set, in ascending order; `set` is the group's, so every invocation
    // takes the same turns.
    while (set != 0)
    {
        uint p = firstbitlow(set);
        set &= set - 1;
        // This invocation's part of the pipeline: its first entry and its clusters placed.
        uint part_entry = first_entry;
        uint cluster_first = 0;
        uint placed_clusters = 0;
        uint placed = 0;
        {
            for (uint j = 0; j < parts; j++)
            {
                TableRecord part = push.meshes[part_first + j];
                if (part.words[0] == p)
                {
                    uint clusters = part.words[2];
                    cluster_first = part.words[1];
                    // The placed clusters are the part's first: its entries are consecutive
                    // and a cluster is placed where its entry is below `E`.
                    uint room = part_entry < push.capacity ? push.capacity - part_entry : 0u;
                    placed_clusters = min(room, clusters);
                    // A cluster's `first_triangle` is the part's triangles before it.
                    placed = placed_clusters < clusters
                        ? push.clusters[cluster_first + placed_clusters].first_triangle
                        : part.words[3];
                    uint unplaced = part.words[3] - placed;
                    if (unplaced > 0)
                    {
                        uint seen = 0;
                        InterlockedAdd(push.counters[COUNTS_UNPLACED + p], unplaced, seen);
                        placed += seen & 0u;
                    }
                    break;
                }
                part_entry += part.words[2];
            }
        }
        uint placed_through = inclusive_sum(lane, placed);
        uint first_triangle =
            group_add(lane, push.counters, COUNTS_RESERVED + p) + placed_through - placed;
        for (uint k = 0; k < placed_clusters; k++)
        {
            uint index = cluster_first + k;
            ClusterRecord cluster = push.clusters[index];
            DrawEntry entry;
            entry.instance = slot;
            entry.cluster = index;
            // A skinned instance's vertices are its range of the pre-pass's output.
            entry.vertex_first = skinned
                ? place.skin + (cluster.vertex_first - mesh_vertex_first)
                : cluster.vertex_first;
            entry.first_triangle = first_triangle + cluster.first_triangle;
            push.entries[part_entry + k] = entry;
        }
    }
}
