// `lactose-terrain`'s two stages (its README, "The stages"): the clipmap's one draw in the
// renderer's geometry pass. The vertex stage is a transcription of `clipmap::centre`,
// `clipmap::vertex`, `clipmap::cell_of`, `clipmap::relative`, `TileEntry::index` and
// `CameraData::clip`, with the face's normal and the same point under the camera before; the
// fragment stage writes the terrain's surface through `lactose.gbuffer`'s pack. Both in
// 32-bit floats, and every lattice coordinate in integers.
import lactose.renderer;
import lactose.surface;
import lactose.gbuffer;

// `TerrainPush`, 40 bytes, which both stages declare whole. An entry-point parameter, never a
// global, so that Metal takes it at `[[buffer(0)]]`, as the renderer's stages do.
struct TerrainPush
{
    // The frame's camera buffer: the view, then the motion.
    GeometryView* view;
    // The tiles buffer, as 4-byte words: the table's entries, then the tiles' samples.
    uint* tiles;
    float base_colour[3];
    float roughness;
    uint side;
    uint table;
};

// `clipmap::LEVELS` and `clipmap::RING`.
static const uint LEVELS = 6;
static const int RING = 128;
// `clipmap::VERTICES`.
static const uint VERTICES = 6 * 128 * 128 * 6;
// `clipmap::CELL`: the module's cell size, in integers.
static const int CELL = int(CELL_SIZE);
// `clipmap::CELL_MAX` and `clipmap::EYE_MAX`.
static const int CELL_MAX = 1 << 24;
static const float EYE_MAX = 1048576.0;
// `TileEntry::EMPTY`, and an entry's words.
static const uint EMPTY = 0xffffffff;
static const uint ENTRY_WORDS = 4;

// A clip position outside the clip volume on every axis.
static const float4 OUTSIDE = float4(2.0, 2.0, 2.0, 1.0);

// `a - b` as the host's `wrapping_sub`: in `uint`, reinterpreted, since a signed overflow is
// undefined in MSL.
int wrapping_sub(int a, int b)
{
    return int(uint(a) - uint(b));
}

int wrapping_add(int a, int b)
{
    return int(uint(a) + uint(b));
}

// `clipmap::centre`, of the eye at `offset` from the centre of `cell`: whether there is one.
bool centre_of(int3 cell, float offset[3], out int2 centre)
{
    centre = int2(0, 0);
    int2 cells = int2(cell.x, cell.z);
    float2 offsets = float2(offset[0], offset[2]);
    for (int axis = 0; axis < 2; axis++)
    {
        if (cells[axis] < -CELL_MAX || cells[axis] > CELL_MAX)
            return false;
        float at = offsets[axis];
        // `isfinite` and the range in one, on the bits: the magnitude's bits order as the
        // magnitude does, and an infinity's and a NaN's are above every finite one's. No
        // comparison of a float decides it, so a compiler's fast math cannot.
        if ((asuint(at) & 0x7fffffffu) > asuint(EYE_MAX))
            return false;
        centre[axis] = cells[axis] * CELL + int(floor(at));
    }
    return true;
}

// `clipmap::origin`.
int2 origin(int2 centre, uint level)
{
    int snap = ~((2 << level) - 1);
    int back = (RING / 2) << level;
    return int2(wrapping_sub(centre.x & snap, back), wrapping_sub(centre.y & snap, back));
}

// `clipmap::cell_of` on one axis: the division rounded toward minus infinity, for a positive
// `side`.
int floor_div(int a, int side)
{
    int q = a / side;
    return (a % side) < 0 ? q - 1 : q;
}

// `clipmap::vertex`'s answer: the quad's corner and the vertex's point, after the stitch.
struct ClipVertex
{
    int2 quad;
    int2 point;
};

// `clipmap::vertex`: whether vertex `v` is drawn about `centre`.
bool clip_vertex(int2 centre, uint v, out ClipVertex result)
{
    // The corners of a quad's two triangles, `(di, dj)`, each anticlockwise seen from above.
    static const uint2 CORNERS[6] = { uint2(0, 0), uint2(1, 1), uint2(1, 0), uint2(0, 0),
        uint2(0, 1), uint2(1, 1) };
    result.quad = int2(0, 0);
    result.point = int2(0, 0);
    uint quad = v / 6;
    uint2 d = CORNERS[v % 6];
    uint ring = uint(RING);
    uint level = quad / (ring * ring);
    uint row = (quad % (ring * ring)) / ring;
    uint column = quad % ring;
    int2 base = origin(centre, level);
    if (level > 0)
    {
        int2 finer = origin(centre, level - 1);
        int2 first = int2(wrapping_sub(finer.x, base.x) >> level,
            wrapping_sub(finer.y, base.y) >> level);
        int c = int(column);
        int r = int(row);
        if (c >= first.x && c < first.x + RING / 2 && r >= first.y && r < first.y + RING / 2)
            return false;
    }
    uint i = column + d.x;
    uint j = row + d.y;
    if (level < LEVELS - 1)
    {
        if ((i == 0 || i == ring) && j % 2 == 1)
            j -= 1;
        if ((j == 0 || j == ring) && i % 2 == 1)
            i -= 1;
    }
    result.quad = int2(wrapping_add(base.x, int(column << level)),
        wrapping_add(base.y, int(row << level)));
    result.point = int2(wrapping_add(base.x, int(i << level)),
        wrapping_add(base.y, int(j << level)));
    return true;
}

// The height of `point` in the tile of the region at `region`, through its entry of the
// table: whether the entry holds that region's tile.
bool height_at(TerrainPush push, int2 region, int2 point, out float height)
{
    height = 0.0;
    // `TileEntry::index`: the cells in two's complement.
    uint mask = push.table - 1;
    uint index = (uint(region.x) & mask) + (uint(region.y) & mask) * push.table;
    uint* entry = push.tiles + index * ENTRY_WORDS;
    uint first = entry[2];
    if (first == EMPTY || int(entry[0]) != region.x || int(entry[1]) != region.y)
        return false;
    int side = int(push.side);
    uint i = uint(wrapping_sub(point.x, region.x * side));
    uint j = uint(wrapping_sub(point.y, region.y * side));
    height = asfloat(push.tiles[first + j * (push.side + 1) + i]);
    return true;
}

// `a * b` as the host's `wrapping_mul`, in `uint` as `wrapping_sub` is.
int wrapping_mul(int a, int b)
{
    return int(uint(a) * uint(b));
}

// `clipmap::relative`: x and z a difference of integers, y the height less the cell's
// metres, an exact product. The earlier camera's cell is not held to `CELL_MAX`, so its
// product wraps as the host's does.
float3 relative(int2 point, float height, int3 cell)
{
    float x = float(wrapping_sub(point.x, wrapping_mul(cell.x, CELL)));
    float z = float(wrapping_sub(point.y, wrapping_mul(cell.z, CELL)));
    return float3(x, height - float(cell.y) * CELL_SIZE, z);
}

// `CameraData::clip`.
float4 clip(CameraData camera, float3 position)
{
    return mul(camera.clip_from_cell, float4(position, 1.0));
}

struct Varyings
{
    float4 position : SV_Position;
    // The clip position, whose `w` is the distance and whose division is the motion's `now`.
    float4 now : TEXCOORD0;
    // The clip position of the same point under the camera before.
    float4 before : TEXCOORD1;
    // The face's normal, the same at its three vertices and never interpolated.
    nointerpolation float3 normal : TEXCOORD2;
};

// One triangle corner: its point on the lattice and its height.
struct Corner
{
    int2 point;
    float height;
};

// Corner `v` of the clipmap about `centre`: whether it is drawn, from a tile on the device.
bool corner(TerrainPush push, int2 centre, uint v, out Corner result)
{
    result.point = int2(0, 0);
    result.height = 0.0;
    ClipVertex vertex;
    if (!clip_vertex(centre, v, vertex))
        return false;
    int side = int(push.side);
    int2 region = int2(floor_div(vertex.quad.x, side), floor_div(vertex.quad.y, side));
    result.point = vertex.point;
    return height_at(push, region, vertex.point, result.height);
}

// `SV_VulkanVertexID` alone: the draw has one instance and a base vertex of zero.
[shader("vertex")]
Varyings vs_main(uint v : SV_VulkanVertexID, uniform TerrainPush push)
{
    ViewData view = push.view.view;
    MotionView motion = push.view.motion;
    Varyings result;
    result.position = OUTSIDE;
    result.now = OUTSIDE;
    result.before = OUTSIDE;
    result.normal = float3(0.0, 1.0, 0.0);
    int2 centre;
    if (v >= VERTICES || !centre_of(view.camera.cell, view.eye, centre))
        return result;
    // The face's three corners, in the draw's order, the same at each of its vertices.
    uint first = v - v % 3;
    Corner corners[3];
    for (uint n = 0; n < 3; n++)
    {
        if (!corner(push, centre, first + n, corners[n]))
            return result;
    }
    // `(b - a) x (c - a)`, its differences on x and z taken in integers.
    float3 ab = float3(float(corners[1].point.x - corners[0].point.x),
        corners[1].height - corners[0].height, float(corners[1].point.y - corners[0].point.y));
    float3 ac = float3(float(corners[2].point.x - corners[0].point.x),
        corners[2].height - corners[0].height, float(corners[2].point.y - corners[0].point.y));
    float3 across = cross(ab, ac);
    float area = dot(across, across);
    result.normal = area > 0.0 ? across / sqrt(area) : float3(0.0, 1.0, 0.0);
    Corner at = corners[v % 3];
    result.now = clip(view.camera, relative(at.point, at.height, view.camera.cell));
    result.position = result.now;
    result.before = clip(motion.before, relative(at.point, at.height, motion.before.cell));
    return result;
}

[shader("fragment")]
GBufferTargets fs_main(Varyings varyings, uniform TerrainPush push)
{
    SurfaceSample sample;
    sample.base_colour = float3(push.base_colour[0], push.base_colour[1], push.base_colour[2]);
    sample.alpha = 1.0;
    sample.normal = varyings.normal;
    sample.roughness = push.roughness;
    sample.emissive = float3(0.0);
    sample.metallic = 0.0;
    sample.occlusion = 1.0;
    sample.model = STANDARD;
    // `MotionView::motion`: zero where the earlier `w` is not above zero.
    float4 now = varyings.now;
    float4 before = varyings.before;
    float2 moved = before.w > 0.0 ? now.xy / now.w - before.xy / before.w : float2(0.0);
    return pack(sample, moved, now.w);
}
