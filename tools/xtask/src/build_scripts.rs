//! A workspace member's build script is named by its manifest, `build = "build.rs"` under
//! `[package]` (D201). The boundary build ID hashes a member's build script where the
//! manifest names one (`crates/app/build.rs`): Cargo's default, a `build.rs` it finds beside
//! a manifest that names none, would change what is built and leave the ID as it was, since
//! the script that computes the ID may name no missing path to Cargo.

use crate::Finding;
use crate::repo::Files;
use crate::workspace::Workspace;

/// The file Cargo takes for a build script when a manifest names none.
const DEFAULT: &str = "build.rs";

/// Checks that every member with a `build.rs` beside its manifest names it there.
#[must_use]
pub fn check(ws: &Workspace, files: &Files) -> Vec<Finding> {
    let mut findings = Vec::new();
    for package in &ws.packages {
        if !files.contains(&format!("{}/{DEFAULT}", package.dir)) {
            continue;
        }
        let path = package.manifest();
        let Some(manifest) = files.text(&path) else {
            findings.push(Finding::new(path, "is missing"));
            continue;
        };
        match manifest.parse::<toml::Table>() {
            Ok(table) if names_default(&table) => {}
            Ok(_) => findings.push(Finding::new(
                path,
                format!(
                    "`{}` holds a `{DEFAULT}` that this manifest does not name: write \
                     `build = \"{DEFAULT}\"` under `[package]`, or the boundary build ID does \
                     not cover the script (D201)",
                    package.name
                ),
            )),
            Err(error) => findings.push(Finding::new(path, error.to_string())),
        }
    }
    findings
}

/// Whether `[package]` holds `build = "build.rs"`.
fn names_default(manifest: &toml::Table) -> bool {
    let build = manifest.get("package").and_then(|package| package.get("build"));
    build.and_then(toml::Value::as_str) == Some(DEFAULT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::fixture::{package, workspace};

    /// The findings for `lactose-sim` with `manifest` and, if `script`, a `build.rs`.
    fn run(manifest: &str, script: bool) -> Vec<String> {
        let mut files = Files::default();
        files.insert("crates/sim/Cargo.toml", manifest);
        if script {
            files.insert("crates/sim/build.rs", "fn main() {}\n");
        }
        let ws = workspace(vec![package("lactose-sim", &[])]);
        check(&ws, &files).iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_build_script_the_manifest_names_passes() {
        assert_eq!(run("[package]\nbuild = \"build.rs\"\n", true), [] as [&str; 0]);
        assert_eq!(run("[package]\nname = \"lactose-sim\"\n", false), [] as [&str; 0]);
        // Another file needs no check: Cargo takes no such file by itself.
        assert_eq!(run("[package]\nbuild = \"script.rs\"\n", false), [] as [&str; 0]);
    }

    #[test]
    fn a_build_script_the_manifest_does_not_name_is_a_finding() {
        let expected = "crates/sim/Cargo.toml: `lactose-sim` holds a `build.rs` that this \
                        manifest does not name: write `build = \"build.rs\"` under `[package]`, \
                        or the boundary build ID does not cover the script (D201)";
        for manifest in [
            "[package]\nname = \"lactose-sim\"\n",
            // Cargo reads these as its default, none and another script.
            "[package]\nbuild = true\n",
            "[package]\nbuild = false\n",
            "[package]\nbuild = \"script.rs\"\n",
            // A key of another table, and a comment, name nothing.
            "[package]\n[dependencies]\nbuild = \"build.rs\"\n",
            "[package]\n# build = \"build.rs\"\n",
        ] {
            assert_eq!(run(manifest, true), [expected], "{manifest}");
        }
    }

    #[test]
    fn a_manifest_that_cannot_be_read_is_a_finding() {
        let found = run("[package\n", true);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("crates/sim/Cargo.toml: "), "{found:?}");
    }
}
