//! `tools/xtask/ci-policy.toml`: the data the checks hold that is not a dependency rule.
//!
//! The file's own comments say what each table means and which architecture section it
//! transcribes.

use serde::Deserialize;

use crate::POLICY_FILE;

#[derive(Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(deny_unknown_fields)]
struct Crates {
    crates: Vec<String>,
}

#[derive(Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(deny_unknown_fields)]
struct Packages {
    packages: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Harness {
    packages: Vec<String>,
    tests: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TestTargets {
    separate: Vec<String>,
}

/// The groups of CI's check jobs. Their names are fixed here, and `cargo xtask boundary`
/// (`check_groups::check_workflow`) requires the workflow's matrix to run each of them once on
/// each platform, so a new group is a finding until the workflow runs it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckGroups {
    base: Vec<String>,
    net: Vec<String>,
    physics: Vec<String>,
    app: Vec<String>,
    client: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPolicy {
    unsafe_crates: Crates,
    lint_file_carriers: Crates,
    feature_roots: Packages,
    harness: Harness,
    miri_split: Packages,
    test_targets: TestTargets,
    check_groups: CheckGroups,
}

/// One package group of CI's check jobs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CheckGroup {
    /// The group's name, which the workflow's matrix names.
    pub name: &'static str,
    /// Its packages, in the table's order.
    pub packages: Vec<String>,
}

/// The parsed policy file.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Policy {
    /// The crates that may contain `unsafe` (architecture section 21).
    pub unsafe_crates: Vec<String>,
    /// The crates outside the boundary that carry the boundary lint file.
    pub lint_file_carriers: Vec<String>,
    /// The shipped binaries, whose boundary feature trees must match (section 8.3).
    pub feature_roots: Vec<String>,
    /// The packages whose tests run under the determinism harness.
    pub harness_packages: Vec<String>,
    /// The tests that record hashes under the harness, by their recorded names.
    pub harness_tests: Vec<String>,
    /// The packages the nightly Miri job splits over several entries, which together must
    /// run each of their tests exactly once.
    pub miri_split: Vec<String>,
    /// The test targets that stay binaries of their own beside a package's `integration`
    /// (D150), each as `package::target`.
    pub separate_test_targets: Vec<String>,
    /// The package groups of CI's check jobs, each built and tested by one job a platform.
    pub check_groups: Vec<CheckGroup>,
}

impl Policy {
    /// Parses the text of the policy file.
    ///
    /// # Errors
    /// If the text is not TOML of the expected shape; unknown tables and keys are errors.
    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: RawPolicy = toml::from_str(text).map_err(|e| format!("{POLICY_FILE}: {e}"))?;
        Ok(Self {
            unsafe_crates: raw.unsafe_crates.crates,
            lint_file_carriers: raw.lint_file_carriers.crates,
            feature_roots: raw.feature_roots.packages,
            harness_packages: raw.harness.packages,
            harness_tests: raw.harness.tests,
            miri_split: raw.miri_split.packages,
            separate_test_targets: raw.test_targets.separate,
            check_groups: vec![
                CheckGroup { name: "base", packages: raw.check_groups.base },
                CheckGroup { name: "net", packages: raw.check_groups.net },
                CheckGroup { name: "physics", packages: raw.check_groups.physics },
                CheckGroup { name: "app", packages: raw.check_groups.app },
                CheckGroup { name: "client", packages: raw.check_groups.client },
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checked_in_file_parses() {
        let policy = Policy::parse(include_str!("../ci-policy.toml")).unwrap();
        assert!(policy.unsafe_crates.contains(&"lactose-core".to_owned()));
        assert_eq!(
            policy.lint_file_carriers,
            ["lactose-reflect-macros", "lactose-ecs-macros", "lactose-present-api"]
        );
        assert!(!policy.harness_tests.is_empty());
        assert_eq!(policy.miri_split, ["lactose-ecs", "lactose-net", "lactose-rhi-null"]);
        assert!(policy.separate_test_targets.contains(&"lactose-ecs::alloc".to_owned()));
    }

    #[test]
    fn an_unknown_table_is_an_error() {
        let text = format!("{}\n[surprise]\nx = 1\n", include_str!("../ci-policy.toml"));
        assert!(Policy::parse(&text).unwrap_err().contains("surprise"));
    }

    #[test]
    fn a_check_group_of_another_name_is_an_error() {
        let text = include_str!("../ci-policy.toml")
            .replace("[check_groups]\n", "[check_groups]\nrest = [\"lactose-core\"]\n");
        assert!(Policy::parse(&text).unwrap_err().contains("rest"));
    }
}
