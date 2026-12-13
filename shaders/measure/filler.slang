// The band's filler (decision 5.17 of the milestone 3 plan): a compute stage that keeps the GPU at
// work between a criterion's frames on Metal, which `lactose-renderer`'s device test dispatches.
// Each thread runs the pushed count of rounds and writes nothing: the write below never happens,
// and stands only so that no compiler drops the rounds.

struct FillerPush
{
    // A buffer the stage never writes in practice, read through a device address.
    uint* out;
    uint rounds;
    // Zero, pushed: a value the compiler cannot fold into the write.
    uint zero;
};

[shader("compute")]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID, uniform FillerPush push)
{
    float x = float(id.x) * 1.0e-3;
    for (uint i = 0; i < push.rounds; i++)
        x = x * 0.999 + 0.5;
    // `x` stays positive: from at least zero, each round keeps it so.
    if (x == -1.0)
        push.out[0] = id.x + push.zero;
}
