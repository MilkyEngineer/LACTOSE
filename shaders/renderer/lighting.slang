// `lactose-renderer`'s lighting: one triangle over the whole target, drawn in the geometry pass
// after the local read (the README, "The geometry pass", step 3). The fragment stage reads the
// five targets through inputs one to five and, for a pixel a surface wrote, writes
// `LightHeader::display(SurfaceSample::lit(..))` of `GBufferTexel::surface`'s sample at
// `ViewData::surface_point`, under the lights of the bin `LightBin::of` names. A pixel no
// surface wrote, a distance of zero, is discarded and keeps the clear.
import lactose.renderer;
import lactose.surface;
import lactose.gbuffer;
import lactose.light;

// Each input with four channels, and a one-channel target read through the first: Slang
// 2026.20 compiles a read of a `SubpassInput<float>` to a scalar `OpImageRead`, which
// `spirv-val` refuses (the README, "The G-buffer's shader interface").
[[vk::input_attachment_index(1)]] [[vk::binding(1, 0)]] SubpassInput<float4> base_input;
[[vk::input_attachment_index(2)]] [[vk::binding(2, 0)]] SubpassInput<float4> normal_input;
[[vk::input_attachment_index(3)]] [[vk::binding(3, 0)]] SubpassInput<float4> emissive_input;
[[vk::input_attachment_index(4)]] [[vk::binding(4, 0)]] SubpassInput<float4> motion_input;
[[vk::input_attachment_index(5)]] [[vk::binding(5, 0)]] SubpassInput<float4> distance_input;

// `LIGHTING_PUSH_BYTES`, 32 bytes, the fragment stage's. An entry-point parameter, never a
// global, so that Metal takes it at `[[buffer(0)]]` (the README, "Metal's buffer index").
struct LightingPush
{
    // The latched view, the camera buffer's first `ViewData::BYTES`.
    ViewData* view;
    // The region's light buffer: the header, then the records.
    LightHeader* lights;
    // The bin table the binning wrote.
    LightBin* bins;
    // The target's extent.
    uint width;
    uint height;
};

// `CELL_SIZE_CONSTANT`: the cell size in metres, which the renderer sets to
// `RenderPosition::CELL_SIZE`.
[[vk::constant_id(0)]] const float cell_size = 0.0;

// The clip position `(4 * (v & 1) - 1, 4 * (v >> 1) - 1, 0, 1)` of vertex `v`: one triangle
// over the whole target. It reads nothing else.
[shader("vertex")]
float4 vs_main(uint vertex : SV_VulkanVertexID) : SV_Position
{
    return float4(float(4 * (vertex & 1)) - 1.0, float(4 * (vertex >> 1)) - 1.0, 0.0, 1.0);
}

// The five inputs are read here, in the entry point: Slang's Metal target refuses a read of
// one anywhere else (its error 56108).
[shader("fragment")]
float4 fs_main(float4 position : SV_Position, uniform LightingPush push) : SV_Target0
{
    float4 base = base_input.SubpassLoad();
    float4 normal = normal_input.SubpassLoad();
    float4 emissive = emissive_input.SubpassLoad();
    float4 motion = motion_input.SubpassLoad();
    float distance = distance_input.SubpassLoad().x;
    if (distance == 0.0)
        discard;
    uint2 pixel = uint2(position.xy);
    uint2 extent = uint2(push.width, push.height);
    ViewData view = push.view[0];
    SurfaceSample sample = surface_of(base, normal, emissive, motion);
    float3 point = surface_point(view, extent, pixel, distance);
    LightBin* bin = push.bins + bin_of(extent, pixel, distance);
    LightHeader header = push.lights[0];
    LightRecord* records = light_records(push.lights);
    return display(header, lit(sample, point, view, header, records, bin, cell_size));
}
