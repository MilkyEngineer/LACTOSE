//! The cooked kinds' bytes (`README.md`, "Cooked kinds"): one module of golden bytes for
//! each kind (D150), each with the round trip both ways, the version rule, the length
//! rule, and its loader given another set of dependencies.

mod material;
mod mesh;
mod static_block;
mod texture;

use core::fmt::Debug;

use lactose_core::{ErrorKind, Result};

/// A `u32`'s four little-endian bytes.
fn word(value: u32) -> [u8; 4] {
    value.to_le_bytes()
}

/// `result` is an error of `kind` whose message names `field` as the kinds name one,
/// "the {kind}'s {field}: ...".
#[track_caller]
fn assert_refused<T: Debug>(result: Result<T>, kind: ErrorKind, field: &str) {
    match result {
        Ok(value) => panic!("accepted, where `{field}` should refuse it: {value:?}"),
        Err(error) => {
            assert_eq!(error.kind(), kind, "{}", error.message());
            let named = format!("'s {field}");
            assert!(error.message().contains(&named), "`{field}` not named: {}", error.message());
        }
    }
}
