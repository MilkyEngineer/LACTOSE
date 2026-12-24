//! The integration tests of `lactose-net-api` as one test binary (D150): each file beside this one
//! is a module of it, named after the file. `common`, the support they share, is declared once
//! here. A file whose name is a codename is a module named for what it holds (CLAUDE.md, Names):
//! `recorded` is `sour.rs`.

#![forbid(unsafe_code)]
#![deny(clippy::modulo_arithmetic)]

mod common;

mod claims;
mod consumers;
mod cost;
mod fold;
mod gather;
mod hook;
#[path = "sour.rs"]
mod recorded;
mod registration;
mod relevance;
mod staged;
