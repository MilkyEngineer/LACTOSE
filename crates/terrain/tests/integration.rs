//! The one integration test binary of `lactose-terrain` (D150): every other file in this
//! directory is a module declared here, so the package links one test executable.
//!
//! The crate is a facade, so the binary holds no test that runs: `consumers` is
//! compile-only, the shapes each later lane writes against.

#![forbid(unsafe_code)]

mod consumers;
