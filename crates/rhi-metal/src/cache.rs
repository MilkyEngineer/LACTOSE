//! What the pipeline cache decides with no driver: the identity its bytes are sealed under,
//! and whether shader validation is on, while which no binary archive is touched.
//! `archive.rs` holds the rest.

use std::ffi::OsStr;

/// The identity a cache is sealed under: this backend's tag, the system's version string, the
/// device's name, its highest Apple GPU family and its architecture's name, a NUL between two
/// parts. An archive holds code compiled for one GPU's architecture by one system's compiler,
/// and Metal does not promise to refuse another's.
pub(crate) fn identity(system: &str, adapter: &str, family: i64, architecture: &str) -> Vec<u8> {
    ["lactose-rhi-metal", system, adapter, &family.to_string(), architecture]
        .join("\0")
        .into_bytes()
}

/// Whether shader validation is on in a process whose `MTL_SHADER_VALIDATION` is `value`:
/// unless the variable is absent, empty or `0`. Metal reads it as an integer (`2` turns the
/// validation on), so a value of any other form counts as on, where the wrong answer costs a
/// cache; taken as off, it could cost the process, since a load of an archive under shader
/// validation can crash it.
pub(crate) fn shader_validation(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value != "0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_validation_is_off_only_for_an_absent_an_empty_and_a_zero_value() {
        for off in [None, Some(""), Some("0")] {
            assert!(!shader_validation(off.map(OsStr::new)), "{off:?} counts as on");
        }
        for on in ["1", "2", "01", "-1", " 1", "1x", "YES", "00", " "] {
            assert!(shader_validation(Some(OsStr::new(on))), "{on:?} counts as off");
        }
    }

    #[test]
    fn each_part_changes_the_identity_and_no_two_run_together() {
        let base = identity("Version 1", "Apple M1", 7, "applegpu_g13g");
        assert_eq!(base, b"lactose-rhi-metal\0Version 1\0Apple M1\x007\0applegpu_g13g");
        let others = [
            identity("Version 2", "Apple M1", 7, "applegpu_g13g"),
            identity("Version 1", "Apple M2", 7, "applegpu_g13g"),
            identity("Version 1", "Apple M1", 8, "applegpu_g13g"),
            identity("Version 1", "Apple M1", 7, "applegpu_g13s"),
            // The same letters, cut between other parts.
            identity("Version 1Apple", " M1", 7, "applegpu_g13g"),
            identity("Version 1", "Apple M17", 0, "applegpu_g13g"),
            identity("Version 1", "Apple M1", 7, ""),
        ];
        for (at, other) in others.iter().enumerate() {
            assert_ne!(*other, base, "{at}");
            assert!(others[..at].iter().all(|earlier| earlier != other), "{at}");
        }
    }
}
