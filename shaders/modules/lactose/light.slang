// The lights as the device reads them, the bins and the standard model (`lactose-renderer`'s
// README, "Lights", "The bins", "The standard model" and "The G-buffer's shader interface"):
// `LightHeader`, `LightRecord`, `LightBin` and the grid's numbers; `LightRecord::relative` and
// `bins`; `LightBin::slice` and `of`; `SurfaceSample::lit`; `LightHeader::display`. Imported as
// `lactose.light` by the binning and by the lighting's and the forward's fragment stages. Each
// function is a transcription of the host's of the same name, in 32-bit floats.
import lactose.renderer;
import lactose.surface;

// 32 bytes: `LightHeader`, at byte 0 of a region's light buffer.
public struct LightHeader
{
    public uint count;
    public uint reserved0;
    public float ambient[3];
    public float exposure;
    public uint reserved1[2];
};

// 64 bytes: `LightRecord`, from byte 32 of the light buffer.
public struct LightRecord
{
    public int cell[3];
    public float offset[3];
    public float range;
    public float cone_scale;
    public float colour[3];
    public float cone_offset;
    public float direction[3];
    public uint reserved;
};

// The records of a region's light buffer, whose address is the header's: they begin at its
// 32nd byte, and only the first `header.count` are the frame's. A pointer to the header is
// what a stage holds, never a struct of the header and an array of records: Slang 2026.20's
// SPIR-V target fails an internal assertion where a function indexes such an array through a
// pointer it is given. The address is moved as an integer: SPIRV-Cross, under MoltenVK 1.4.2,
// writes a cast of the pointer `lights + 1` as a cast of the header it points at, which MSL
// refuses.
public LightRecord* light_records(LightHeader* lights)
{
    return (LightRecord*)((uint64_t)lights + 32);
}

// 128 bytes: `LightBin`.
public struct LightBin
{
    public uint count;
    public uint lights[31];
};

// `LightBin::COLUMNS`, `ROWS`, `SLICES`, `COUNT` and `LIGHTS`.
public static const uint BIN_COLUMNS = 32;
public static const uint BIN_ROWS = 18;
public static const uint BIN_SLICES = 24;
public static const uint BIN_COUNT = BIN_COLUMNS * BIN_ROWS * BIN_SLICES;
public static const uint BIN_LIGHTS = 31;
// `LightBin::NEAREST`.
public static const float BIN_NEAREST = 0.1875;

// `LightRecord::relative`: the record's position in metres from the centre of `cell`.
public float3 light_relative(LightRecord record, int3 cell, float cell_size)
{
    return relative_at(record.cell, record.offset, cell, cell_size);
}

// `LightBin::index`.
public uint bin_index(uint column, uint row, uint slice)
{
    return (slice * BIN_ROWS + row) * BIN_COLUMNS + column;
}

// `LightBin::slice`: the larger taken before the subtraction, so no nearer distance wraps.
public uint bin_slice(float distance)
{
    uint from_nearest = max(asuint(distance) >> 22, 248u) - 248u;
    return min(from_nearest, BIN_SLICES - 1);
}

// `LightBin::of`: the column and the row of the pixel's centre in integers, and the slice.
public uint bin_of(uint2 extent, uint2 pixel, float distance)
{
    uint column = (2 * pixel.x + 1) * 16 / extent.x;
    uint row = (2 * pixel.y + 1) * 9 / extent.y;
    return bin_index(column, row, bin_slice(distance));
}

// Where slice `s`, from 1 to 23, begins: `2^(s / 2 - 3) * (1 + 0.5 * (s % 2))`, the power of two
// built from its bits so that it is exact on every device.
float slice_begins(uint s)
{
    float power = asfloat(uint(int(s / 2) - 3 + 127) << 23);
    return power * ((s & 1) != 0 ? 1.5 : 1.0);
}

// `LightBin::depths`.
public float2 bin_depths(uint slice)
{
    if (slice == 0)
        return float2(0.0, BIN_NEAREST);
    if (slice >= BIN_SLICES - 1)
        return float2(slice_begins(BIN_SLICES - 1), asfloat(0x7f7fffffu));
    return float2(slice_begins(slice), slice_begins(slice + 1));
}

// One plane's test of `LightRecord::bins`: whether the sphere is out past the plane.
bool out_past(float e, bool outside, float bound, float length, float rr)
{
    return outside && e * e > rr * (length + bound * bound);
}

// `LightRecord::bins`: whether the light is listed in bin `bin` of `view`.
public bool light_bins(LightRecord record, ViewData view, uint bin, float cell_size)
{
    float3 r0 = view.camera.clip_from_cell[0].xyz;
    float3 r1 = view.camera.clip_from_cell[1].xyz;
    float3 r3 = view.camera.clip_from_cell[3].xyz;
    float3 eye = float3(view.eye[0], view.eye[1], view.eye[2]);
    float3 c = light_relative(record, view.camera.cell, cell_size) - eye;
    float a = dot(r0, c);
    float b = dot(r1, c);
    float w = dot(r3, c);
    float r = record.range;
    float rr = r * r;
    float x = float(bin % BIN_COLUMNS);
    float y = float(bin / BIN_COLUMNS % BIN_ROWS);
    uint s = bin / (BIN_COLUMNS * BIN_ROWS);
    float xl = x / 16.0 - 1.0;
    float xr = (x + 1.0) / 16.0 - 1.0;
    float yt = 1.0 - y / 9.0;
    float yb = 1.0 - (y + 1.0) / 9.0;
    float x2 = dot(r0, r0);
    float y2 = dot(r1, r1);
    float e = a - xl * w;
    if (out_past(e, e < 0.0, xl, x2, rr))
        return false;
    e = a - xr * w;
    if (out_past(e, e > 0.0, xr, x2, rr))
        return false;
    e = b - yt * w;
    if (out_past(e, e > 0.0, yt, y2, rr))
        return false;
    e = b - yb * w;
    if (out_past(e, e < 0.0, yb, y2, rr))
        return false;
    float2 depths = bin_depths(s);
    return !(w + r < depths.x || w - r > depths.y);
}

static const float PI = 3.14159265358979;

// `SurfaceSample::lit`, over the records of `bin` in its order, at most `BIN_LIGHTS` of them:
// what the host's sums over every record, which a light the bin does not list adds nothing to
// but by rounding (the README, "The bins").
public float3 lit(
    SurfaceSample sample, float3 point, ViewData view, LightHeader header, LightRecord* records,
    LightBin* bin, float cell_size)
{
    float3 n = sample.normal;
    float3 eye = float3(view.eye[0], view.eye[1], view.eye[2]);
    float3 v = normalize(eye - point);
    float nv = max(dot(n, v), 1e-4);
    float al = max(sample.roughness, 0.045);
    al = al * al;
    float al2 = al * al;
    float3 cd = sample.base_colour * (1.0 - sample.metallic);
    float3 f0 = 0.04 * (1.0 - sample.metallic) + sample.base_colour * sample.metallic;
    float3 sum = float3(0.0);
    uint listed = min(bin.count, BIN_LIGHTS);
    for (uint k = 0; k < listed; k++)
    {
        LightRecord record = records[bin.lights[k]];
        float3 t = light_relative(record, view.camera.cell, cell_size) - point;
        float d2 = dot(t, t);
        float range2 = record.range * record.range;
        if (d2 >= range2)
            continue;
        float3 l = t / sqrt(d2);
        float nl = dot(n, l);
        if (nl <= 0.0)
            continue;
        float3 h = normalize(l + v);
        float nh = saturate(dot(n, h));
        float vh = saturate(dot(v, h));
        float q = nh * nh * (al2 - 1.0) + 1.0;
        float d = al2 / (PI * q * q);
        float visibility = 0.5 / (nl * (nv * (1.0 - al) + al) + nv * (nl * (1.0 - al) + al));
        float grazing = pow(1.0 - vh, 5.0);
        float ratio = d2 / range2;
        float window = saturate(1.0 - ratio * ratio);
        window = window * window;
        float3 direction = float3(record.direction[0], record.direction[1], record.direction[2]);
        float cone = saturate(dot(direction, -l) * record.cone_scale + record.cone_offset);
        cone = cone * cone;
        float falloff = window * cone * nl / max(d2, 1e-4);
        float3 fresnel = f0 + (1.0 - f0) * grazing;
        float3 reflected = cd / PI + d * visibility * fresnel;
        float3 colour = float3(record.colour[0], record.colour[1], record.colour[2]);
        sum += reflected * colour * falloff;
    }
    float3 ambient = float3(header.ambient[0], header.ambient[1], header.ambient[2]);
    return sample.emissive + ambient * sample.base_colour * sample.occlusion + sum;
}

// One channel of `LightHeader::display`, before the target's conversion to eight bits.
float display_channel(float exposure, float radiance)
{
    float x = min(exposure * max(radiance, 0.0), 1.0);
    return x <= 0.0031308 ? 12.92 * x : 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

// `LightHeader::display`: the encoded channels and an alpha of one, which the lit target's
// conversion rounds to the eight bits the host gives.
public float4 display(LightHeader header, float3 radiance)
{
    float e = header.exposure;
    return float4(
        display_channel(e, radiance.x),
        display_channel(e, radiance.y),
        display_channel(e, radiance.z),
        1.0);
}
