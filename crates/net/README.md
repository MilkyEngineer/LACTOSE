# lactose-net

Networking: the server end and the client end, the network thread and its staging queues,
the packer and the receiver, the reliable ordered channel, input queues, clock sync, and the
UDP, loopback and impaired transports (MILKMAN; log target `milkman`).

| | |
|---|---|
| Tier | backend |
| Determinism boundary | outside |
| Unsafe | none, `#![forbid(unsafe_code)]` |

**Status: facade.** The contract arrives with the facade's commits.
