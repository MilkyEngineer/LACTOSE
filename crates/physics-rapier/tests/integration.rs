//! The integration tests of `lactose-physics-rapier` as one test binary (D150): each file beside
//! this one is a module of it, named after the file. `common` and `support`, the support they
//! share, are declared once here. `global_pool.rs` and `memory.rs` are targets of their own, for
//! the reasons `Cargo.toml` gives. A file whose name is a codename is a module named for what it
//! holds (CLAUDE.md, Names): `recorded` is `sour.rs`.

#![forbid(unsafe_code)]
#![deny(clippy::modulo_arithmetic)]

#[path = "../../physics-api/tests/common/mod.rs"]
mod common;
mod support;

mod backend;
mod checkpoint;
mod collision;
mod conformance;
mod copy;
mod cost;
mod determinism;
mod events;
mod pool;
mod queries;
#[path = "sour.rs"]
mod recorded;
mod reload;
mod rest;
mod scenes;
mod snapshot;
