//! The one integration test binary of `lactose-terrain` (D150): every other file in this
//! directory is a module declared here, so the package links one test executable.
//!
//! `consumers` is compile-only, the shapes each later lane writes against; the others are
//! the proofs of `README.md`, "Proof", each module named as its rows name it.

#![forbid(unsafe_code)]

mod clipmap;
mod consumers;
mod device;
mod export;
mod provider;
mod source;
mod tile;
