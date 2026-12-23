//! The target of `memory-m3`, a binary of its own: its worlds are read by `AllocTag`, which
//! needs `TaggedAlloc` as the process's allocator, and a binary has one (D150).

#![forbid(unsafe_code)]
