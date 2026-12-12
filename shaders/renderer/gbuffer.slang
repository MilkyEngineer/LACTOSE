// `lactose-renderer`'s G-buffer pass type: the sixteen pipelines of the geometry pass, each
// stage specialised by its pipeline's axes (the README, "The geometry pass" and "The G-buffer's
// shader interface"). The vertex stage draws the compacted index's vertex of its entry's
// instance, a transcription of `SceneInstance::drawn`, `DrawnInstance::apply` and
// `CameraData::clip`, and the same point in the frame before ("Motion"). The fragment stage
// samples the material's four textures, calls the surface switch once and writes
// `GBufferTexel::pack`'s rule through `lactose.gbuffer`. Both in 32-bit floats.
import lactose.renderer;
import lactose.heap;
import lactose.surface;
import lactose.gbuffer;

// `GEOMETRY_PUSH_BYTES`, the head, 64 bytes, which both stages declare whole. An entry-point
// parameter, never a global, so that Metal takes it at `[[buffer(0)]]` (the README, "Metal's
// buffer index").
struct GeometryPush
{
    GeometryView* view;
    DrawEntry* entries;
    InstancePlace* places;
    InstanceTurn* turns;
    // The vertex pool, or for a `Pipeline::SKINNED` pipeline the pre-pass's output.
    Vertex* vertices;
    ClusterRecord* clusters;
    MaterialRecord* materials;
    float fraction;
    uint zero;
};

// `CELL_SIZE_CONSTANT`: the cell size in metres, which the renderer sets to
// `RenderPosition::CELL_SIZE`.
[[vk::constant_id(0)]] const float cell_size = 0.0;
// `AXES_CONSTANT`: the pipeline's axes, `Pipeline::index`.
[[vk::constant_id(1)]] const uint axes = 0;

struct Varyings
{
    float4 position : SV_Position;
    // The clip position, whose `w` is the distance and whose division is the motion's `now`.
    float4 now : TEXCOORD0;
    // The clip position the same point of the instance had in the frame before.
    float4 before : TEXCOORD1;
    // The position in metres from the centre of the camera's cell.
    float3 at : TEXCOORD2;
    // The vertex's normal, turned by its instance's rotation.
    float3 normal : TEXCOORD3;
    float2 uv : TEXCOORD4;
    // The material's record, the cluster's `ClusterRecord::material`.
    nointerpolation uint material : TEXCOORD5;
};

// `CameraData::clip`.
float4 clip(CameraData camera, float3 position)
{
    return mul(camera.clip_from_cell, float4(position, 1.0));
}

// `SV_VulkanVertexID` alone: the draw has one instance and a base vertex of zero, so it is the
// compacted index on every backend.
[shader("vertex")]
Varyings vs_main(uint index : SV_VulkanVertexID, uniform GeometryPush push)
{
    DrawEntry entry = push.entries[index >> INDEX_VERTEX_BITS];
    uint local = index & ((1u << INDEX_VERTEX_BITS) - 1);
    Vertex vertex = push.vertices[entry.vertex_first + local];
    InstancePlace* place = push.places + entry.instance;
    InstanceTurn* turn = push.turns + entry.instance;
    ViewData view = push.view.view;
    MotionView motion = push.view.motion;
    float3 v = float3(vertex.position[0], vertex.position[1], vertex.position[2]);
    float3 n = float3(vertex.normal[0], vertex.normal[1], vertex.normal[2]);
    // A vertex-deformed pipeline is binned and drawn as the others: its deformation is not
    // milestone 3's.
    float fraction = push.fraction;
    float3 moved = drawn_apply(place, turn, fraction, view.camera.cell, cell_size, v);
    float earlier = fraction - motion.step;
    float3 then = drawn_apply(place, turn, earlier, motion.before.cell, cell_size, v);
    Varyings result;
    result.now = clip(view.camera, moved);
    result.position = result.now;
    result.before = clip(motion.before, then);
    result.at = moved;
    result.normal = rotate(turn_drawn(turn, fraction), n);
    result.uv = float2(vertex.uv[0], vertex.uv[1]);
    ClusterRecord cluster = push.clusters[entry.cluster];
    result.material = cluster.material;
    // A cluster is binned by its pipeline, so every vertex a draw reaches is of a cluster of
    // the draw's axes. One that is not is outside the clip volume's `x <= w` plane, and is
    // clipped: the test is the vertex stage's one read of `AXES_CONSTANT`, which a stage
    // declares only where it reads it.
    if (cluster.pipeline != axes)
        result.position = float4(2.0, 2.0, 2.0, 1.0);
    return result;
}

// Texture use `slot` of `material`, sampled at `uv`: `heap[slot]` with `samplers[index]`.
float4 sample_texture(MaterialRecord material, uint use, float2 uv)
{
    uint word = material.textures[use];
    uint slot = word & ((1u << SLOT_BITS) - 1);
    uint index = word >> SLOT_BITS;
    return heap.images[nonuniform_slot(slot)].Sample(heap.samplers[nonuniform_slot(index)], uv);
}

// The frame from screen-space derivatives (the README, "The standard surface"): the tangent
// along `u`, the bitangent along `v`, and `n`, whichever way `ddy` runs and whichever face is
// seen.
void derivative_frame(float3 p, float2 uv, float3 n, out float3 t, out float3 b)
{
    float3 dp1 = ddx(p);
    float3 dp2 = ddy(p);
    float2 duv1 = ddx(uv);
    float2 duv2 = ddy(uv);
    float3 dp2perp = cross(dp2, n);
    float3 dp1perp = cross(n, dp1);
    float3 tangent = dp2perp * duv1.x + dp1perp * duv2.x;
    float3 bitangent = dp2perp * duv1.y + dp1perp * duv2.y;
    float largest = max(dot(tangent, tangent), dot(bitangent, bitangent));
    float k = largest > 0.0 ? sign(dot(dp1, dp2perp)) * rsqrt(largest) : 0.0;
    t = tangent * k;
    b = bitangent * k;
}

[shader("fragment")]
GBufferTargets fs_main(
    Varyings varyings,
    bool front : SV_IsFrontFace,
    uniform GeometryPush push)
{
    MaterialRecord material = push.materials[varyings.material];
    float3 n = normalize(varyings.normal);
    float2 uv = varyings.uv;
    SurfaceInput input;
    // `TextureUse`'s order: the base colour, the normal, the surface, the emissive texture.
    input.base = sample_texture(material, 0, uv);
    input.normal = sample_texture(material, 1, uv).rgb;
    input.surface = sample_texture(material, 2, uv).rgb;
    input.emissive = sample_texture(material, 3, uv).rgb;
    float3 t;
    float3 b;
    derivative_frame(varyings.at, uv, n, t, b);
    input.frame[0] = t;
    input.frame[1] = b;
    input.frame[2] = n;
    input.material = material;
    SurfaceSample sample = surface_sample(material.surface, input);
    if (!front)
        sample.normal = -sample.normal;
    if ((axes & ALPHA_TESTED) != 0 && sample.alpha < material.alpha_cutoff)
        discard;
    // `MotionView::motion`: zero where the earlier `w` is not above zero.
    float4 now = varyings.now;
    float4 before = varyings.before;
    float2 moved = before.w > 0.0 ? now.xy / now.w - before.xy / before.w : float2(0.0);
    return pack(sample, moved, now.w);
}
