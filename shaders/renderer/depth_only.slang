// `lactose-renderer`'s depth-only pass type: sixteen pipelines made at load and bound by no frame
// of milestone 3, which has no shadow and no cascade (the README, "The pipelines made at load").
// The vertex stage is the G-buffer's, `shaders/renderer/gbuffer.slang`, with the position and
// what the alpha test reads alone; the fragment stage, which the eight pipelines with
// `Pipeline::ALPHA_TESTED` have, discards by `MaterialRecord::sample`'s `alpha` against the
// cut-off and writes no colour. A change of the G-buffer's vertex stage is a change of this one.
import lactose.renderer;
import lactose.heap;

// `GEOMETRY_PUSH_BYTES`, the head, 64 bytes, which both stages declare whole: the G-buffer's.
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

// `CELL_SIZE_CONSTANT`.
[[vk::constant_id(0)]] const float cell_size = 0.0;
// `AXES_CONSTANT`: the pipeline's axes, `Pipeline::index`.
[[vk::constant_id(1)]] const uint axes = 0;

struct Varyings
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
    // The material's record, the cluster's `ClusterRecord::material`.
    nointerpolation uint material : TEXCOORD1;
};

// The G-buffer's vertex stage, the position alone.
[shader("vertex")]
Varyings vs_main(uint index : SV_VulkanVertexID, uniform GeometryPush push)
{
    DrawEntry entry = push.entries[index >> INDEX_VERTEX_BITS];
    uint local = index & ((1u << INDEX_VERTEX_BITS) - 1);
    Vertex vertex = push.vertices[entry.vertex_first + local];
    InstancePlace* place = push.places + entry.instance;
    InstanceTurn* turn = push.turns + entry.instance;
    ViewData view = push.view.view;
    float3 v = float3(vertex.position[0], vertex.position[1], vertex.position[2]);
    float3 moved = drawn_apply(place, turn, push.fraction, view.camera.cell, cell_size, v);
    Varyings result;
    result.position = mul(view.camera.clip_from_cell, float4(moved, 1.0));
    result.uv = float2(vertex.uv[0], vertex.uv[1]);
    ClusterRecord cluster = push.clusters[entry.cluster];
    result.material = cluster.material;
    // As the G-buffer's: a vertex of a cluster of other axes is clipped.
    if (cluster.pipeline != axes)
        result.position = float4(2.0, 2.0, 2.0, 1.0);
    return result;
}

// `MaterialRecord::sample`'s `alpha`: the base colour's factor times the base texture's alpha,
// saturated, against the cut-off. The texture is sampled as the G-buffer's stage samples it.
[shader("fragment")]
void fs_main(Varyings varyings, uniform GeometryPush push)
{
    MaterialRecord material = push.materials[varyings.material];
    uint word = material.textures[0];
    uint slot = word & ((1u << SLOT_BITS) - 1);
    uint index = word >> SLOT_BITS;
    float4 base = heap.images[nonuniform_slot(slot)].Sample(
        heap.samplers[nonuniform_slot(index)], varyings.uv);
    float alpha = saturate(material.base_colour[3] * base.a);
    if ((axes & ALPHA_TESTED) != 0 && alpha < material.alpha_cutoff)
        discard;
}
