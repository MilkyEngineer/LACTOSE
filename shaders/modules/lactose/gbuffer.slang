// The G-buffer's five targets and the rule a surface is written to them by (`lactose-renderer`'s
// README, "The G-buffer" and "The G-buffer's shader interface"): `GBufferTexel::pack`, which
// every G-buffer fragment stage writes through, the renderer's and a provider's, and by no
// line of its own; the reading, `GBufferTexel::surface`'s rule, and `ViewData::surface_point`,
// which the lighting's fragment stage reads through. Imported as `lactose.gbuffer`.
import lactose.renderer;
import lactose.surface;

// The five outputs, colour attachments one to five. Attachment zero, the lit target, is not
// written: a G-buffer pipeline's write mask for it is empty.
public struct GBufferTargets
{
    // The base colour, linear, which the `Rgba8Srgb` target encodes, and the occlusion.
    [[vk::location(1)]] public float4 base : SV_Target1;
    // Byte `k` of the normal's word in each channel, red the lowest, as `(k + 0.25) / 255`.
    [[vk::location(2)]] public float4 normal : SV_Target2;
    // The emissive radiance and the roughness.
    [[vk::location(3)]] public float4 emissive : SV_Target3;
    // The motion, the metallic factor and the model.
    [[vk::location(4)]] public float4 motion : SV_Target4;
    // The clip position's `w`.
    [[vk::location(5)]] public float distance : SV_Target5;
};

// The largest finite half float.
static const float HALF_MAX = 65504.0;

// `x` rounded to the nearest whole number, ties to even, as the host's `round_ties_even`.
float round_even(float x)
{
    float r = floor(x + 0.5);
    if (r - x == 0.5 && fmod(r, 2.0) != 0.0)
        r -= 1.0;
    return r;
}

// `s` of `GBufferTexel::pack`: one at or above zero, minus one below it.
float2 sign_of(float2 p)
{
    return float2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
}

// The normal's word: octahedral, `x` in bits 0 to 15 and `y` in bits 16 to 31.
public uint octahedral(float3 n)
{
    float sum = abs(n.x) + abs(n.y) + abs(n.z);
    float2 p = n.xy / sum;
    if (n.z < 0.0)
        p = (1.0 - abs(p.yx)) * sign_of(p);
    float x = round_even((p.x * 0.5 + 0.5) * 65535.0);
    float y = round_even((p.y * 0.5 + 0.5) * 65535.0);
    return uint(x) | uint(y) << 16;
}

// `GBufferTexel::pack`: what a stage writes for `sample`, a motion of `motion` and a distance
// of `distance`. The device converts the base colour to sRGB and the four-channel floats to
// half floats; a channel above the largest finite half float is written as that, so no texel
// holds an infinity.
public GBufferTargets pack(SurfaceSample sample, float2 motion, float distance)
{
    GBufferTargets targets;
    targets.base = float4(sample.base_colour, sample.occlusion);
    uint word = octahedral(sample.normal);
    uint4 bytes = uint4(word & 255, (word >> 8) & 255, (word >> 16) & 255, word >> 24);
    targets.normal = (float4(bytes) + 0.25) / 255.0;
    float4 emissive = float4(sample.emissive, sample.roughness);
    targets.emissive = clamp(emissive, -HALF_MAX, HALF_MAX);
    float4 rest = float4(motion, sample.metallic, float(sample.model));
    targets.motion = clamp(rest, -HALF_MAX, HALF_MAX);
    targets.distance = distance;
    return targets;
}

// `GBufferTexel::surface`'s normal: each channel `v` the byte `round(v * 255)`, the four the
// word, then the octahedral word decoded and normalised.
float3 normal_of(float4 channels)
{
    uint4 b = uint4(round(channels * 255.0));
    uint word = b.x | (b.y << 8) | (b.z << 16) | (b.w << 24);
    float2 p = float2(float(word & 0xffff), float(word >> 16)) / 65535.0 * 2.0 - 1.0;
    float3 n = float3(p, 1.0 - abs(p.x) - abs(p.y));
    float t = max(-n.z, 0.0);
    n.xy -= sign_of(n.xy) * t;
    return normalize(n);
}

// `GBufferTexel::surface`: the sample of a pixel a surface wrote, from the four values the
// lighting's entry point loaded from inputs one to four, each `SubpassInput<float4>`. The
// device decoded the base colour from sRGB. It takes the values and not the inputs, since
// Slang's Metal target refuses a read of an input outside the entry point (its error 56108).
public SurfaceSample surface_of(float4 base, float4 normal, float4 emissive, float4 motion)
{
    SurfaceSample sample;
    sample.base_colour = base.rgb;
    sample.alpha = 1.0;
    sample.normal = normal_of(normal);
    sample.roughness = emissive.w;
    sample.emissive = emissive.xyz;
    sample.metallic = motion.z;
    sample.occlusion = base.w;
    sample.model = uint(motion.w);
    return sample;
}

// `ViewData::surface_point`: the point on the ray through the centre of `pixel` at the
// G-buffer's distance, in metres from the centre of the camera's cell.
public float3 surface_point(ViewData view, uint2 extent, uint2 pixel, float distance)
{
    float3 r0 = view.camera.clip_from_cell[0].xyz;
    float3 r1 = view.camera.clip_from_cell[1].xyz;
    float3 r3 = view.camera.clip_from_cell[3].xyz;
    float x = (float(pixel.x) + 0.5) / float(extent.x) * 2.0 - 1.0;
    float y = 1.0 - (float(pixel.y) + 0.5) / float(extent.y) * 2.0;
    float3 eye = float3(view.eye[0], view.eye[1], view.eye[2]);
    return eye + distance * (r3 + x * r0 / dot(r0, r0) + y * r1 / dot(r1, r1));
}
