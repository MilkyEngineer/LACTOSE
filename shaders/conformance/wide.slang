// The conformance suite's indices of 2^24 and above: each vertex's position read through the
// device address in the push block at its vertex number less 2^24, so that the triangles land
// only where the draw's indices reach the vertex stage whole, past the `2^24 - 1` a device
// without `fullDrawIndexUint32` is held to; and every fragment of the colour in the push
// block.

struct Push
{
    float4* positions;
    uint2 unused;
    float4 colour;
};

[[vk::push_constant]] ConstantBuffer<Push> push;

[shader("vertex")]
float4 vs_main(uint vertex : SV_VulkanVertexID) : SV_Position
{
    // Unsigned: an index below 2^24 would wrap to an address far outside the buffer, and no
    // case draws one.
    return push.positions[vertex - (1u << 24)];
}

[shader("fragment")]
float4 fs_main() : SV_Target0
{
    return push.colour;
}
