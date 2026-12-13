// `lactose-renderer`'s forward pass type: sixteen pipelines made at load for the geometry pass's
// six attachments, the lit target written and the five masked, and bound by no frame of
// milestone 3, since `lactose-rhi-api` has no blend state (the README, "The pipelines made at
// load"). The vertex stage is the G-buffer's, `shaders/renderer/gbuffer.slang`, line for line;
// the fragment stage evaluates the surface as the G-buffer's does and then lights it as the
// lighting's stage does, by `LightBin::of`, `SurfaceSample::lit` and `LightHeader::display`, at
// the fragment's own position. A change of the G-buffer's stages is a change of these.
import lactose.renderer;
import lactose.heap;
import lactose.surface;
import lactose.light;

// `GEOMETRY_PUSH_BYTES`, the head, 64 bytes: the G-buffer's, which the vertex stage declares.
struct GeometryPush
{
    GeometryView* view;
    DrawEntry* entries;
    InstancePlace* places;
    InstanceTurn* turns;
    Vertex* vertices;
    ClusterRecord* clusters;
    MaterialRecord* materials;
    float fraction;
    uint zero;
};

// `FORWARD_PUSH_BYTES`, 88 bytes, the fragment stage's: the head, then the region's light
// buffer (64), its header and then its records, the bin table (72) and the target's extent
// (80).
struct ForwardPush
{
    GeometryPush head;
    LightHeader* lights;
    LightBin* bins;
    uint width;
    uint height;
};

// `CELL_SIZE_CONSTANT`.
[[vk::constant_id(0)]] const float cell_size = 0.0;
// `AXES_CONSTANT`: the pipeline's axes, `Pipeline::index`.
[[vk::constant_id(1)]] const uint axes = 0;

// The G-buffer's.
struct Varyings
{
    float4 position : SV_Position;
    float4 now : TEXCOORD0;
    float4 before : TEXCOORD1;
    float3 at : TEXCOORD2;
    float3 normal : TEXCOORD3;
    float2 uv : TEXCOORD4;
    nointerpolation uint material : TEXCOORD5;
};

// `CameraData::clip`.
float4 clip(CameraData camera, float3 position)
{
    return mul(camera.clip_from_cell, float4(position, 1.0));
}

// The G-buffer's vertex stage.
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
    if (cluster.pipeline != axes)
        result.position = float4(2.0, 2.0, 2.0, 1.0);
    return result;
}

// The G-buffer's.
float4 sample_texture(MaterialRecord material, uint use, float2 uv)
{
    uint word = material.textures[use];
    uint slot = word & ((1u << SLOT_BITS) - 1);
    uint index = word >> SLOT_BITS;
    return heap.images[nonuniform_slot(slot)].Sample(heap.samplers[nonuniform_slot(index)], uv);
}

// The G-buffer's.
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
float4 fs_main(Varyings varyings, bool front : SV_IsFrontFace, uniform ForwardPush push)
    : SV_Target0
{
    MaterialRecord material = push.head.materials[varyings.material];
    float3 n = normalize(varyings.normal);
    float2 uv = varyings.uv;
    SurfaceInput input;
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
    ViewData view = push.head.view.view;
    uint2 extent = uint2(push.width, push.height);
    float distance = varyings.now.w;
    LightBin* bin = push.bins + bin_of(extent, uint2(varyings.position.xy), distance);
    LightHeader header = push.lights[0];
    LightRecord* records = light_records(push.lights);
    float3 radiance = lit(sample, varyings.at, view, header, records, bin, cell_size);
    return display(header, radiance);
}
