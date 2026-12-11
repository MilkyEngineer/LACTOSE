// `lactose-renderer`'s reset: the cull pass's first dispatch, one invocation, which writes
// every word of the counters zero.
import lactose.renderer;

// `RESET_PUSH_BYTES`, 8 bytes. An entry-point parameter, never a global, so that Metal takes it
// at `[[buffer(0)]]` (the README, "Metal's buffer index").
struct ResetPush
{
    uint* counters;
};

[shader("compute")]
[numthreads(1, 1, 1)]
void cs_main(uniform ResetPush push)
{
    for (uint word = 0; word < COUNTS_WORDS; word++)
        push.counters[word] = 0;
}
