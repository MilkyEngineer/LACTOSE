// `lactose-renderer`'s skinning pre-pass: each invocation writes one vertex of a palette's range
// of the output, as `SkinVertex::apply` states the rule; this is a transcription of it, in its
// order. A dispatch writes its palette's range alone and no two of a frame's ranges overlap, so
// the invocations write disjoint vertices in any order and the frame's dispatches need no
// barrier between them, though the RHI orders them all the same (its README, "States"). No
// workgroup memory, no atomic and no barrier.
import lactose.renderer;

// `SKIN_PUSH_BYTES`, 56 bytes. An entry-point parameter, never a global, so that Metal takes it
// at `[[buffer(0)]]` (the README, "Metal's buffer index").
struct SkinPush
{
    // The vertex pool's first vertex.
    Vertex* vertices;
    // The skin pool's first vertex.
    SkinVertex* skins;
    // The region's first bone.
    BoneTransform* palettes;
    // The output's first vertex.
    Vertex* output;
    // The mesh's first vertex in the vertex pool.
    uint vertex_first;
    // Its first vertex in the skin pool.
    uint skin_first;
    // The range's first vertex in the output.
    uint output_first;
    // The palette's first bone.
    uint palette_first;
    // The dispatch's vertices.
    uint count;
    uint zero;
};

// `SKIN_GROUP`.
[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID, uniform SkinPush push)
{
    uint i = id.x;
    if (i >= push.count)
        return;
    Vertex vertex = push.vertices[push.vertex_first + i];
    SkinVertex skin = push.skins[push.skin_first + i];
    float position[3] = { 0.0, 0.0, 0.0 };
    float normal[3] = { 0.0, 0.0, 0.0 };
    for (uint k = 0; k < 4; k++)
    {
        // An influence of weight zero adds nothing, and its joint is not read.
        uint weight = (skin.weights >> (8 * k)) & 0xff;
        if (weight == 0)
            continue;
        float w = float(weight) / 255.0;
        uint joint = (skin.joints >> (8 * k)) & 0xff;
        BoneTransform bone = push.palettes[push.palette_first + joint];
        for (uint r = 0; r < 3; r++)
        {
            float a = bone.rows[4 * r];
            float b = bone.rows[4 * r + 1];
            float c = bone.rows[4 * r + 2];
            float t = bone.rows[4 * r + 3];
            float p[3] = vertex.position;
            float n[3] = vertex.normal;
            position[r] += w * (a * p[0] + b * p[1] + c * p[2] + t);
            normal[r] += w * (a * n[0] + b * n[1] + c * n[2]);
        }
    }
    float length = sqrt(normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]);
    Vertex skinned;
    skinned.position = position;
    for (uint r = 0; r < 3; r++)
        skinned.normal[r] = length == 0.0 ? vertex.normal[r] : normal[r] / length;
    skinned.uv = vertex.uv;
    push.output[push.output_first + i] = skinned;
}
