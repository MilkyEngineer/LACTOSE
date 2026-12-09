// `lactose-renderer`'s scatter: each invocation applies one entry of a dispatch to the slot's
// lines of the place, turn and base streams, as `SceneInstance::free` and
// `SceneInstance::scatter` state the rule; this is a transcription of them. No two entries of
// a dispatch name one slot, so the invocations write disjoint lines in any order.
import lactose.renderer;

// `SCATTER_PUSH_BYTES`, 48 bytes. An entry-point parameter, never a global, so that Metal
// takes it at `[[buffer(0)]]` (the README, "Metal's buffer index").
struct ScatterPush
{
    // The place stream's first line.
    InstancePlace* places;
    // The turn stream's first line.
    InstanceTurn* turns;
    // The base stream's first placement: a line for each dynamic slot.
    Placement* bases;
    // The region's first row; zero where the dispatch's entries are all `FREE`, and then
    // never read.
    StagingRow* rows;
    // The dispatch's first entry.
    ScatterEntry* entries;
    uint count;
    uint zero;
};

// `SCATTER_GROUP`.
[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID, uniform ScatterPush push)
{
    uint i = id.x;
    if (i >= push.count)
        return;
    ScatterEntry entry = push.entries[i];
    InstancePlace* place = push.places + entry.slot;
    if ((entry.flags & FREE) != 0)
    {
        place.flags = 0;
        return;
    }
    StagingRow row = push.rows[entry.row];
    InstanceTurn* turn = push.turns + entry.slot;
    Placement* base = push.bases + entry.slot;
    if ((entry.flags & TAKE_BASE) != 0)
    {
        base.cell = place.current_cell;
        base.offset = place.current_offset;
        base.rotation = turn.current;
    }
    bool from_base = (entry.flags & HAS_BASE) != 0 && (row.flags & NO_INTERPOLATE) == 0;
    Placement previous = from_base ? *base : row.placement;
    place.previous_cell = previous.cell;
    place.previous_offset = previous.offset;
    turn.previous = previous.rotation;
    place.current_cell = row.placement.cell;
    place.current_offset = row.placement.offset;
    turn.current = row.placement.rotation;
    place.flags = LIVE;
}
