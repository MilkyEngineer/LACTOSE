// The conformance suite's G-buffer: six colour attachments in the renderer's formats, the lit
// target Rgba8Unorm, then Rgba8Srgb (base), Rgba8Unorm (normal, the four bytes of one word),
// Rgba16Float (emissive), Rgba16Float (motion) and R32Float (distance). One draw writes the
// five; a second, after the local read, reads all five and writes one of them to the lit
// target as whole 255ths, which the case compares exactly. Every input is SubpassInput<float4>
// and a one-channel target is read through its first channel: Slang 2026.20 compiles a read of
// a SubpassInput<float> or <uint> to a scalar OpImageRead that spirv-val refuses. The normal's
// byte k is written as (k + 0.25) / 255 and read as round(v * 255), and each of its four bytes
// takes all 256 values over the 64 by 64 target.

[[vk::input_attachment_index(1)]] [[vk::binding(1, 0)]] SubpassInput<float4> base;
[[vk::input_attachment_index(2)]] [[vk::binding(2, 0)]] SubpassInput<float4> normal;
[[vk::input_attachment_index(3)]] [[vk::binding(3, 0)]] SubpassInput<float4> emissive;
[[vk::input_attachment_index(4)]] [[vk::binding(4, 0)]] SubpassInput<float4> motion;
[[vk::input_attachment_index(5)]] [[vk::binding(5, 0)]] SubpassInput<float4> distance;

[shader("vertex")]
float4 vs_main(uint vertex : SV_VulkanVertexID) : SV_Position
{
    float2 corner = float2(float((vertex << 1) & 2), float(vertex & 2));
    return float4(corner * 2.0 - 1.0, 0.0, 1.0);
}

float to_linear(float s)
{
    return s <= 0.04045 ? s / 12.92 : pow((s + 0.055) / 1.055, 2.4);
}

float to_srgb(float l)
{
    return l <= 0.0031308 ? l * 12.92 : 1.055 * pow(l, 1.0 / 2.4) - 0.055;
}

// The normal word's four bytes at pixel p, the case's `normal_bytes`.
uint4 normal_bytes(uint2 p)
{
    uint i = p.x + 64u * p.y;
    return uint4(i & 255u, (i >> 4) & 255u, (i * 167u + 89u) & 255u, ((i >> 4) * 73u + 200u) & 255u);
}

float4 bytes_of(uint word)
{
    return float4(float(word & 255u), float((word >> 8) & 255u), float((word >> 16) & 255u), float(word >> 24));
}

// The renderer's write rule: byte k of the word as (k + 0.25) / 255, red the lowest.
float4 write_word(uint word)
{
    return (bytes_of(word) + 0.25) / 255.0;
}

// The renderer's read rule: each channel v is the byte round(v * 255).
uint read_word(float4 v)
{
    uint4 b = uint4(round(v * 255.0));
    return b.x | (b.y << 8) | (b.z << 16) | (b.w << 24);
}

struct Written
{
    [[vk::location(1)]] float4 base : SV_Target1;
    [[vk::location(2)]] float4 normal : SV_Target2;
    [[vk::location(3)]] float4 emissive : SV_Target3;
    [[vk::location(4)]] float4 motion : SV_Target4;
    [[vk::location(5)]] float distance : SV_Target5;
};

[shader("fragment")]
Written fs_write(float4 position : SV_Position)
{
    uint2 p = uint2(position.xy);
    float x = float(p.x);
    float y = float(p.y);
    uint4 n = normal_bytes(p);
    Written w;
    w.base = float4(to_linear(x / 255.0), to_linear(y / 255.0), to_linear(200.0 / 255.0), 77.0 / 255.0);
    w.normal = write_word(n.x | (n.y << 8) | (n.z << 16) | (n.w << 24));
    w.emissive = float4(x, y, x + y + 0.5, -3.25);
    w.motion = float4(-x / 16.0, y / 64.0, 0.375, 2047.0);
    w.distance = x + y * 256.0 + 0.75;
    return w;
}

// What a stage that reads the G-buffer has of one pixel.
struct Read
{
    float4 base;
    uint normal;
    float4 emissive;
    float4 motion;
    float distance;
};

// The reading out of line, from the five values the entry point loaded, so each reader's
// pipeline reads all five inputs.
[noinline]
Read read_all(float4 b, float4 n, float4 e, float4 m, float4 d)
{
    Read r;
    r.base = b;
    r.normal = read_word(n);
    r.emissive = e;
    r.motion = m;
    r.distance = d.x;
    return r;
}

// Inlined into each reader: Slang's Metal target refuses a SubpassInput read outside the
// fragment entry point (its error 56108).
[ForceInline]
Read loaded()
{
    return read_all(base.SubpassLoad(), normal.SubpassLoad(), emissive.SubpassLoad(), motion.SubpassLoad(), distance.SubpassLoad());
}

float unit(float v)
{
    return round(v) / 255.0;
}

[shader("fragment")]
float4 fs_base() : SV_Target0
{
    float4 b = loaded().base;
    return float4(unit(to_srgb(b.r) * 255.0), unit(to_srgb(b.g) * 255.0), unit(to_srgb(b.b) * 255.0), unit(b.a * 255.0));
}

// The normal's four bytes as read, written out by the write rule.
[shader("fragment")]
float4 fs_normal() : SV_Target0
{
    return write_word(loaded().normal);
}

[shader("fragment")]
float4 fs_emissive() : SV_Target0
{
    float4 e = loaded().emissive;
    return float4(unit(e.r), unit(e.g), unit(e.b - 0.5), unit(-e.a * 16.0));
}

[shader("fragment")]
float4 fs_motion() : SV_Target0
{
    float4 m = loaded().motion;
    return float4(unit(-m.r * 16.0), unit(m.g * 64.0), unit(m.b * 80.0), unit(m.a - 2000.0));
}

[shader("fragment")]
float4 fs_distance() : SV_Target0
{
    float d = loaded().distance;
    uint q = uint(d);
    return float4(float(q & 255u), float(q >> 8), round((d - float(q)) * 200.0), 255.0) / 255.0;
}
