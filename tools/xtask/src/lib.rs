//! The CI driver: the tier check, the static boundary checks, the feature-tree comparison, the
//! check of crates built from a patched copy and the mode runner of the determinism harness
//! (architecture sections 3, 8.2, 8.3 and 21).
//!
//! Leaf tier, outside the determinism boundary. See `README.md`.
//!
//! Every check is a pure function from parsed inputs to a list of [`Finding`]s. The binary in
//! `main.rs` only gathers the inputs (the tier file, `cargo metadata`, file contents) and
//! prints what the checks return. [`heavy`] is not a check: it bounds how many heavy
//! commands run at once on one machine. Nor is [`measure`]: it runs the milestone
//! measurements and writes their result files. [`check_groups`] is a check, and also prints
//! the packages of the group a CI check job builds. Nor is [`slang`]: it installs the pinned
//! Slang release, which the binary's `gpu` command cooks the engine's shaders with. Nor is
//! [`vulkan`]: it holds the pinned validation layer, the loader's environment for a driver
//! and the rule a device test passes by, for the `gpu` command's Vulkan step. Nor is
//! [`scene`]: it writes a test scene's sources by running `lactose-scene-gen`'s binary, and
//! [`client`] is the client binary's fixed-frame runs over two of them, for `gpu --client` and
//! for [`measure`], whose [`condition`] reads the machine a GPU's figure is taken on.

#![forbid(unsafe_code)]

pub mod boundary;
pub mod build_scripts;
pub mod check_groups;
pub mod client;
pub mod condition;
pub mod features;
pub mod harness;
pub mod heavy;
pub mod measure;
pub mod miri;
pub mod pace;
pub mod policy;
pub mod repo;
mod rust_source;
pub mod scene;
pub mod slang;
pub mod test_targets;
pub mod tiers;
pub mod vendor;
pub mod vulkan;
pub mod workspace;

use std::fmt;

/// One violation of a rule, printed as `path: message`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Finding {
    /// The file the finding is about, relative to the repository root, with `/` separators.
    pub path: String,
    /// What is wrong and, where it is not obvious, what would make it right.
    pub message: String,
}

impl Finding {
    /// A finding about `path`.
    pub fn new(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self { path: path.into(), message: message.into() }
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

/// The repository-relative path of the tier file, which holds every dependency rule.
pub const TIER_FILE: &str = "crate-tiers.toml";

/// The repository-relative path of the data the checks hold that is not a dependency rule.
pub const POLICY_FILE: &str = "tools/xtask/ci-policy.toml";

/// The repository-relative path of the architecture document, whose unsafe policy table the
/// policy file transcribes.
pub const ARCHITECTURE: &str = "docs/architecture.md";

/// The repository-relative path of the project instructions, whose Names table lists the
/// codenames that no module may carry.
pub const NAMES: &str = "CLAUDE.md";
