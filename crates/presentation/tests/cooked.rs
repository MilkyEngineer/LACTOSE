//! The render kinds' bytes (`README.md`, "The render kinds"): one module of golden bytes for
//! each kind (D150), each with the round trip both ways, the version rule, the length rule,
//! each refusal by the field it names, and its loader given another set of dependencies.

mod clip;
mod skeleton;

use core::fmt::Debug;

use lactose_core::{ErrorKind, Result};

/// A `u32`'s four little-endian bytes.
fn word(value: u32) -> [u8; 4] {
    value.to_le_bytes()
}

/// `f32` bits, written out.
const ZERO: [u8; 4] = [0, 0, 0, 0];
const HALF: [u8; 4] = [0, 0, 0, 0x3F];
const ONE: [u8; 4] = [0, 0, 0x80, 0x3F];
const MINUS_ONE: [u8; 4] = [0, 0, 0x80, 0xBF];
const QUARTER: [u8; 4] = [0, 0, 0x80, 0x3E];
const THREE_FIFTHS: [u8; 4] = [0x9A, 0x99, 0x19, 0x3F];
const FOUR_FIFTHS: [u8; 4] = [0xCD, 0xCC, 0x4C, 0x3F];

/// `result` is an error of `kind` whose message names `field` as the kinds name one,
/// "the {kind}'s {field}: ...".
#[track_caller]
fn assert_refused<T: Debug>(result: Result<T>, kind: ErrorKind, field: &str) {
    match result {
        Ok(value) => panic!("accepted, where `{field}` should refuse it: {value:?}"),
        Err(error) => {
            assert_eq!(error.kind(), kind, "{}", error.message());
            let named = format!("'s {field}:");
            assert!(error.message().contains(&named), "`{field}` not named: {}", error.message());
        }
    }
}
