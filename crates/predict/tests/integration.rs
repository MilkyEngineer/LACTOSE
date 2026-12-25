//! The integration tests of `lactose-predict` as one test binary (D150): each file beside this one
//! is a module of it, named after the file. `common`, the support they share, is declared once
//! here. `logs.rs` is a target of its own, for the reason `Cargo.toml` gives. A file whose name is
//! a codename is a module named for what it holds (CLAUDE.md, Names): `recorded` is `sour.rs`.

#![forbid(unsafe_code)]
#![deny(clippy::modulo_arithmetic)]

mod common;

mod check;
mod claims;
mod consumers;
mod corrections;
mod cost;
mod hook;
mod physics;
mod presentation;
#[path = "sour.rs"]
mod recorded;
mod regions;
mod resync;
mod ring;
mod steps;
mod substitution;
