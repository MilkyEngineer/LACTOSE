// `lactose-renderer`'s tag: each invocation writes one `TagEntry` of a dispatch to its slot's
// line of the place stream, as `SceneInstance::tag` states the rule; this is a transcription
// of it. No two entries of a frame's batch name one slot, so the invocations write disjoint
// lines in any order.
import lactose.renderer;

// `TAG_PUSH_BYTES`, 24 bytes. An entry-point parameter, never a global, so that Metal takes it
// at `[[buffer(0)]]` (the README, "Metal's buffer index").
struct TagPush
{
    // The place stream's first line.
    InstancePlace* places;
    // The dispatch's first entry, in the region's tag buffer.
    TagEntry* entries;
    uint count;
    uint zero;
};

// `SCATTER_GROUP`.
[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID, uniform TagPush push)
{
    uint i = id.x;
    if (i >= push.count)
        return;
    TagEntry entry = push.entries[i];
    InstancePlace* place = push.places + entry.slot;
    place.mesh = entry.mesh;
    place.skin = entry.skin;
    place.scale = entry.scale;
}
