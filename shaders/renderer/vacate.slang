// `lactose-renderer`'s vacate: each invocation clears the flags of one slot's line of the
// place stream in a run, as `SceneInstance::free` states the rule; this is a transcription of
// it. A run's slots are distinct, so the invocations write disjoint lines in any order.
import lactose.renderer;

// `VACATE_PUSH_BYTES`, 16 bytes. An entry-point parameter, never a global, so that Metal takes
// it at `[[buffer(0)]]` (the README, "Metal's buffer index").
struct VacatePush
{
    // The place stream's first line.
    InstancePlace* places;
    // The run's first slot.
    uint first;
    // Its length: the dispatch's slots.
    uint count;
};

// `SCATTER_GROUP`.
[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID, uniform VacatePush push)
{
    uint i = id.x;
    if (i >= push.count)
        return;
    InstancePlace* place = push.places + (push.first + i);
    place.flags = 0;
}
