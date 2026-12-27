//! What a test makes a replace fail with, behind the feature `test-hooks`, which only
//! dev-dependencies turn on (`README.md`, "Verification"). Nothing here is part of the
//! crate's interface.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

pub use crate::backend::blocking::ReplaceStep;

/// The failures armed and not yet taken, of every pool of the process: a test arms one for
/// a pool it cannot reach, such as the one `lactose_app::Headless` starts.
static ARMED: Mutex<Vec<(PathBuf, ReplaceStep, ErrorKind)>> = Mutex::new(Vec::new());

/// Fails `step` of the next replace of `path`, as the replace spells it, with a system error
/// of `kind`. The replace after it is not failed.
pub fn fail_next_replace(path: impl Into<PathBuf>, step: ReplaceStep, kind: ErrorKind) {
    ARMED.lock().unwrap_or_else(PoisonError::into_inner).push((path.into(), step, kind));
}

/// The failure armed for `step` of a replace of `path`, taken.
pub(crate) fn take(path: &Path, step: ReplaceStep) -> Option<ErrorKind> {
    let mut armed = ARMED.lock().unwrap_or_else(PoisonError::into_inner);
    let at = armed.iter().position(|(of, at, _)| of == path && *at == step)?;
    Some(armed.remove(at).2)
}
