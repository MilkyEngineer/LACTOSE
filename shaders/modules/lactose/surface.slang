// What a surface is at one fragment, and the cooked switch that evaluates a material's surface
// (`lactose-renderer`'s README, "The standard surface"): `SurfaceSample` and `SurfaceInput` as
// the host's types have them, and `surface_sample`. Imported as `lactose.surface` by the
// fragment stage of each of the three pass types, and by a provider's. The host's statement of
// the standard surface is `MaterialRecord::sample`, in 32-bit floats.
import lactose.renderer;

// `SurfaceSample`, frozen: its fields, their order, types, units and ranges are the host's.
public struct SurfaceSample
{
    public float3 base_colour;
    public float alpha;
    public float3 normal;
    public float roughness;
    public float3 emissive;
    public float metallic;
    public float occlusion;
    public uint model;
};

// `SurfaceSample::STANDARD`.
public static const uint STANDARD = 0;

// `SurfaceInput`, and after its fields the record of the material the fragment is drawn with,
// which the host's `MaterialRecord::sample` takes as `self`.
public struct SurfaceInput
{
    public float4 base;
    public float3 normal;
    public float3 surface;
    public float3 emissive;
    // The tangent, the bitangent and the unit normal.
    public float3 frame[3];
    public MaterialRecord material;
};

// `MaterialRecord::sample`: the standard surface, surface zero of the switch.
public SurfaceSample standard_surface(SurfaceInput input)
{
    MaterialRecord material = input.material;
    float3 base_factor =
        float3(material.base_colour[0], material.base_colour[1], material.base_colour[2]);
    float3 m = (input.normal * 255.0 - 128.0) / 127.0;
    m.x *= material.normal_scale;
    m.y *= material.normal_scale;
    float3 sum = m.x * input.frame[0] - m.y * input.frame[1] + m.z * input.frame[2];
    float length = dot(sum, sum);
    SurfaceSample sample;
    sample.base_colour = saturate(base_factor * input.base.rgb);
    sample.alpha = saturate(material.base_colour[3] * input.base.a);
    sample.normal = length > 0.0 ? sum / sqrt(length) : input.frame[2];
    sample.roughness = saturate(material.roughness * input.surface.y);
    sample.emissive = float3(material.emissive[0], material.emissive[1], material.emissive[2])
        * input.emissive;
    sample.metallic = saturate(material.metallic * input.surface.z);
    sample.occlusion = 1.0 + material.occlusion * (input.surface.x - 1.0);
    sample.model = STANDARD;
    return sample;
}

// The cooked switch, called once by each fragment stage with `MaterialRecord::surface`, which
// no other line of a stage reads. `Renderer::admit` refuses a surface that is not zero, so the
// default, the same case, is not reached.
public SurfaceSample surface_sample(uint surface, SurfaceInput input)
{
    switch (surface)
    {
    case 0:
        return standard_surface(input);
    default:
        return standard_surface(input);
    }
}
