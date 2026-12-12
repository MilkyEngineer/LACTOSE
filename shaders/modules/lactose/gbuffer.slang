// The G-buffer's five targets and the rule a surface is written to them by (`lactose-renderer`'s
// README, "The G-buffer" and "The G-buffer's shader interface"): `GBufferTexel::pack`, which
// every G-buffer fragment stage writes through, the renderer's and a provider's, and by no
// line of its own. Imported as `lactose.gbuffer`.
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
