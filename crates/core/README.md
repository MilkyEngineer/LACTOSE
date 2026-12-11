# lactose-core

The vocabulary every other crate shares.

| | |
|---|---|
| Tier | foundation |
| Determinism boundary | inside |
| Unsafe | yes, see `SAFETY.md` |

## What it holds

| Module | Contents |
|---|---|
| `id` | `EntityId`, `NetId`, `PredictionKey`, `StableKey`, `EntityRef`, `PlayerId`, `Tick`, `SystemKey`, `ComponentKey` (architecture section 7) |
| `hash` | `xxh64` as a `const fn`, so name-derived keys are computed at compile time |
| `map` | `FixedHashMap`: fixed hasher, no observable iteration order |
| `array` | `PlainArray<T, N>`: a fixed array that is plain data for any plain-data element |
| `handle` | `Handle<T>` and `HandleTable<T>` |
| `arena` | `Arena`, the bump allocator behind per-job scratch memory and scope job storage |
| `alloc` | `TaggedAlloc`, `AllocTag` and `TagScope`: live memory accounted per subsystem |
| `error` | `Error`, `ErrorKind` and `Result` (architecture section 19). Each `ErrorKind` has a stable `u8` code for journals, saves and the wire |
| `thread_class` | `ThreadClass::enter` and `fp`: scheduling class and floating-point state for any thread |
| `typed_plain_data!` | declares a plain-data newtype with a compile-time-only type parameter, so a crate that forbids `unsafe` can define a typed reference field such as `AssetRef<T>` |

## Rules a caller should know

- `EntityId` has no ordering on purpose. Anything stored, ordered, sent or used to key
  randomness is a `StableKey`.
- A component field that refers to an entity is an `EntityRef`, the padding-free form of
  `Option<StableKey>`. Its all-zero value is the empty reference.
- `FixedHashMap` can only be traversed through `sorted()`.
- `Arena` never drops what it holds, so its typed methods take `Copy` types.
- Binaries install `TaggedAlloc` as the global allocator. A subsystem charges its allocations
  by holding `AllocTag::X.scope()`. The executor carries the tag across threads.
- Any thread that runs engine work calls `ThreadClass::enter` first. That includes threads the
  executor does not own.

## Hash throughput

`xxh64` reads each word as one load, so the one-shot call runs at the reference crate's
speed. `tests/hash_throughput.rs`, an ignored test, prints both rates at 64 B, 4 KiB, 1 MiB
and 64 MiB, each the median of 101 samples, and asserts the two hashes agree:
`cargo nextest run -p lactose-core --release --test hash_throughput --run-ignored only
--no-capture`, with `uptime` before and after.

| GB/s (10^9 bytes) | 64 B | 4 KiB | 1 MiB | 64 MiB |
|---|---|---|---|---|
| `xxh64`, bytes indexed one by one (8b3e2cd) | 2.44 | 3.23 | 3.36 | 3.33 |
| `xxh64`, whole words | 9.49 | 14.07 | 14.64 | 14.27 |
| `xxhash_rust::xxh64::xxh64` | 9.56 | 14.30 | 14.64 | 14.52 |

Apple M1, release, lane `xxh64-words`: load averages 3.81 3.76 8.08 for the first row, its
reference beside it at 9.32, 14.23, 14.36 and 14.25; 3.55 3.72 7.89 for the second and third,
the same before and after each run. A second run of the whole-word form at 3.35 3.67 7.85 gave
9.66, 14.30, 14.37 and 14.29, the reference 9.68, 14.30, 14.37 and 14.32.
