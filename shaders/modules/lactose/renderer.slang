// The records `lactose-renderer`'s shaders read and write, as its README's "The shader
// interface" and "The scene's shader interface", "Records", declare them: valid under
// Vulkan's standard layout rules for a physical storage buffer with no `scalarBlockLayout`,
// so a placement is arrays of 4-byte scalars and never vectors. Imported as
// `lactose.renderer` by each stage of `shaders/renderer/`. The host's statement of each is
// the crate's type of the same name; a change here is a change there.

// 40 bytes: the cell (0), the offset from its centre in metres (12), the rotation `x y z w`
// (24).
public struct Placement
{
    public int cell[3];
    public float offset[3];
    public float rotation[4];
};

// 48 bytes.
public struct StagingRow
{
    public Placement placement;
    public uint flags;
    public uint reserved;
};

// 12 bytes.
public struct ScatterEntry
{
    public uint slot;
    public uint row;
    public uint flags;
};

// 64 bytes: a slot's line of the place stream, `InstancePlace`.
public struct InstancePlace
{
    public int previous_cell[3];
    public float previous_offset[3];
    public int current_cell[3];
    public float current_offset[3];
    public float scale;
    public uint mesh;
    public uint flags;
    public uint skin;
};

// 32 bytes: a slot's line of the turn stream, `InstanceTurn`, each rotation `x y z w`.
public struct InstanceTurn
{
    public float previous[4];
    public float current[4];
};

// 16 bytes: a tag of a dynamic slot's line, `TagEntry`.
public struct TagEntry
{
    public uint slot;
    public uint mesh;
    public uint skin;
    public float scale;
};

// 80 bytes: the matrix from metres about the cell's centre to clip space, column `c` and row
// `r` at index `4 * c + r` (0); the camera's cell (64).
public struct CameraData
{
    public column_major float4x4 clip_from_cell;
    public int3 cell;
    public uint reserved;
};

// `StagingRow::NO_INTERPOLATE`.
public static const uint NO_INTERPOLATE = 1;
// `ScatterEntry::FREE`, `TAKE_BASE` and `HAS_BASE`.
public static const uint FREE = 1;
public static const uint TAKE_BASE = 2;
public static const uint HAS_BASE = 4;
// `InstancePlace::LIVE`.
public static const uint LIVE = 1;

// `RenderPosition::CELL_SIZE`: the cull's stages take no specialisation constant
// (`README.md`, "The scene's shader interface"), so the cell size is the module's.
public static const float CELL_SIZE = 64.0;
// `InstancePlace::NO_MESH` and `NO_SKIN`.
public static const uint NO_MESH = 0xffffffff;
public static const uint NO_SKIN = 0xffffffff;
// `MeshRecord::SKINNED`.
public static const uint SKINNED = 1;
// `shader::COMPACT_ROW`.
public static const uint COMPACT_ROW = 1024;
// `shader::INDEX_VERTEX_BITS`.
public static const uint INDEX_VERTEX_BITS = 7;

// 16 bytes: a record of the mesh table, read as four words. Which kind it is, `MeshRecord`,
// `LevelRecord` or `PartRecord`, is its index's, never a tag in it.
public struct TableRecord
{
    public uint words[4];
};

// 24 bytes: `ClusterRecord`.
public struct ClusterRecord
{
    public uint vertex_first;
    public uint index_first;
    public uint first_triangle;
    public uint triangles;
    public uint material;
    public uint pipeline;
};

// 16 bytes: `DrawEntry`.
public struct DrawEntry
{
    public uint instance;
    public uint cluster;
    public uint vertex_first;
    public uint first_triangle;
};

// 8 bytes: `PipelineRange`.
public struct PipelineRange
{
    public uint first_index;
    public uint capacity;
};

// 208 bytes: `ViewData`, the camera (0), the eye (80), the level-of-detail scale (92), the six
// planes `(n.x, n.y, n.z, d)` plane by plane (96), the range (192).
public struct ViewData
{
    public CameraData camera;
    public float eye[3];
    public float lod_scale;
    public float planes[24];
    public float range;
    public uint reserved[3];
};

// The words of `CullCounts`, which the stages reach as an array of `uint` so that each add is
// to one word through the pushed address: `reserved` (0), `unplaced` (16), `entries` (32),
// `instances` (33).
public static const uint COUNTS_RESERVED = 0;
public static const uint COUNTS_UNPLACED = 16;
public static const uint COUNTS_ENTRIES = 32;
public static const uint COUNTS_INSTANCES = 33;
// `CullCounts::BYTES` in words.
public static const uint COUNTS_WORDS = 36;
// `Pipeline::COUNT`.
public static const uint PIPELINES = 16;

// `RenderPosition::relative_to(cell)` at `cell_size`: the cells subtracted as `uint` and the
// result reinterpreted as `int` before anything becomes a float, which wraps on every target
// where a signed overflow is undefined in MSL.
public float3 relative_at(int position_cell[3], float offset[3], int3 cell, float cell_size)
{
    float3 result;
    for (int axis = 0; axis < 3; axis++)
    {
        int cells = int(uint(position_cell[axis]) - uint(cell[axis]));
        result[axis] = float(cells) * cell_size + offset[axis];
    }
    return result;
}

// `InstancePlace::centre`: each position relative to `cell`, then `p + (c - p) * fraction`.
public float3 centre(InstancePlace* place, float fraction, int3 cell, float cell_size)
{
    float3 from = relative_at(place.previous_cell, place.previous_offset, cell, cell_size);
    float3 to = relative_at(place.current_cell, place.current_offset, cell, cell_size);
    return from + (to - from) * fraction;
}
