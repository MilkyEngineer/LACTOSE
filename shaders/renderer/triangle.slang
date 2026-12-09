// `lactose-renderer`'s triangle pass: every held slot drawn as `shader::TRIANGLE`, at
// `CameraData::clip(SceneInstance::drawn(fraction, camera.cell).transform.apply(vertex))`, in
// the colour `shader::PALETTE[slot % 7]`. The vertex stage is a transcription of
// `InstancePlace::centre`, `InstanceTurn::drawn`, `CellTransform::apply` and
// `CameraData::clip`, in 32-bit floats. It reads no scale: a renderer without a scene tags
// nothing, so a dynamic line's scale is never written.
import lactose.renderer;

// `TRIANGLE_PUSH_BYTES`, 40 bytes, the vertex stage's alone: the fragment stage reads nothing
// of it and declares no block. An entry-point parameter, never a global, so that Metal takes
// it at `[[buffer(0)]]` (the README, "Metal's buffer index").
struct TrianglePush
{
    // The place stream's first line.
    InstancePlace* places;
    // The turn stream's first line.
    InstanceTurn* turns;
    // The frame's camera.
    CameraData* camera;
    // The triangle's first vertex, three `float` each.
    float* vertices;
    float fraction;
    uint zero;
};

// `CELL_SIZE_CONSTANT`: the cell size in metres, which the renderer sets to
// `RenderPosition::CELL_SIZE`. Zero unless set, so a pipeline made without it puts every cell
// at the camera's.
[[vk::constant_id(0)]] const float cell_size = 0.0;

struct Varyings
{
    float4 position : SV_Position;
    // The slot, which the fragment stage colours by.
    nointerpolation uint slot : TEXCOORD0;
};

// `RenderPosition::relative_to(cell)`: the cells subtracted as `uint` and the result
// reinterpreted as `int` before anything becomes a float, which wraps on every target where a
// signed overflow is undefined in MSL.
float3 relative(int position_cell[3], float offset[3], int3 cell)
{
    float3 result;
    for (int axis = 0; axis < 3; axis++)
    {
        int cells = int(uint(position_cell[axis]) - uint(cell[axis]));
        result[axis] = float(cells) * cell_size + offset[axis];
    }
    return result;
}

float4 quaternion(float rotation[4])
{
    return float4(rotation[0], rotation[1], rotation[2], rotation[3]);
}

[shader("vertex")]
Varyings vs_main(
    uint vertex : SV_VulkanVertexID,
    uint slot : SV_VulkanInstanceID,
    uniform TrianglePush push)
{
    Varyings result;
    result.slot = slot;
    InstancePlace* place = push.places + slot;
    if ((place.flags & LIVE) == 0)
    {
        // Outside the clip volume's `x <= w` plane: clipping discards the triangle, with depth
        // clamp or without.
        result.position = float4(2.0, 2.0, 2.0, 1.0);
        return result;
    }
    InstanceTurn* turn = push.turns + slot;
    CameraData* camera = push.camera;
    float t = push.fraction;
    // `InstancePlace::centre`.
    float3 from = relative(place.previous_cell, place.previous_offset, camera.cell);
    float3 to = relative(place.current_cell, place.current_offset, camera.cell);
    float3 position = from + (to - from) * t;
    // `InstanceTurn::drawn`.
    float4 p = quaternion(turn.previous);
    float4 c = quaternion(turn.current);
    if (dot(p, c) < 0.0)
        c = -c;
    float4 q = p + (c - p) * t;
    q = q / sqrt(dot(q, q));
    // `CellTransform::apply`.
    float3 v = float3(
        push.vertices[3 * vertex], push.vertices[3 * vertex + 1], push.vertices[3 * vertex + 2]);
    float3 inner = cross(q.xyz, v) + q.w * v;
    float3 moved = position + (v + 2.0 * cross(q.xyz, inner));
    // `CameraData::clip`.
    result.position = mul(camera.clip_from_cell, float4(moved, 1.0));
    return result;
}

// `shader::PALETTE`, each channel over 255.
static const uint3 PALETTE[7] = {
    uint3(255, 0, 0), uint3(0, 255, 0), uint3(0, 0, 255), uint3(255, 255, 0),
    uint3(255, 0, 255), uint3(0, 255, 255), uint3(255, 255, 255),
};

struct Colour
{
    [[vk::location(0)]] float4 colour : SV_Target0;
};

[shader("fragment")]
Colour fs_main(nointerpolation uint slot : TEXCOORD0)
{
    Colour result;
    result.colour = float4(float3(PALETTE[slot % 7]) / 255.0, 1.0);
    return result;
}
