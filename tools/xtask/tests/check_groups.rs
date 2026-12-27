//! `cargo xtask boundary` and `cargo xtask group` over temporary workspaces whose check groups
//! leave a member out, or whose workflow leaves a group out: the binary, not only the check,
//! must report each, since CI's policy job reads `boundary` and each check job reads `group`.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Exit status of a run that found violations, as opposed to one that could not run (2).
const FINDINGS: i32 = 1;

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{}: {e}", parent.display()));
    }
    fs::write(path, contents).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn run(command: &mut Command, ws: &Path) -> Output {
    command
        .current_dir(ws)
        .env("CARGO_TARGET_DIR", ws.join("target"))
        .output()
        .unwrap_or_else(|e| panic!("{command:?}: {e}"))
}

/// A temporary workspace named `name` of six members, `lactose-one` to `lactose-six`, with
/// the repository's tier file, its policy with `groups` as the `[check_groups]` table, and
/// `workflow` as its ci.yml.
fn scratch(name: &str, groups: &str, workflow: &str) -> PathBuf {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ws = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    if ws.exists() {
        fs::remove_dir_all(&ws).unwrap_or_else(|e| panic!("{}: {e}", ws.display()));
    }
    let members = ["one", "two", "three", "four", "five", "six"];
    let list: Vec<String> = members.iter().map(|name| format!("\"crates/{name}\"")).collect();
    write(
        &ws.join("Cargo.toml"),
        &format!("[workspace]\nmembers = [{}]\nresolver = \"3\"\n", list.join(", ")),
    );
    for name in members {
        write(
            &ws.join(format!("crates/{name}/Cargo.toml")),
            &format!(
                "[package]\nname = \"lactose-{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\
                 publish = false\n"
            ),
        );
        write(&ws.join(format!("crates/{name}/src/lib.rs")), "#![forbid(unsafe_code)]\n");
    }
    let tiers = fs::read_to_string(repository.join("crate-tiers.toml")).unwrap();
    write(&ws.join("crate-tiers.toml"), &tiers);
    let policy = fs::read_to_string(repository.join("tools/xtask/ci-policy.toml")).unwrap();
    let policy = policy.replace("\r\n", "\n");
    let (before, _) = policy.split_once("\n[check_groups]\n").expect("a [check_groups] table");
    write(&ws.join("tools/xtask/ci-policy.toml"), &format!("{before}\n[check_groups]\n{groups}"));
    write(&ws.join(".github/workflows/ci.yml"), workflow);
    let cargo = env::var("CARGO").unwrap_or_else(|_| env!("CARGO").to_owned());
    let lock = run(Command::new(&cargo).args(["generate-lockfile", "--offline"]), &ws);
    assert!(lock.status.success(), "{}", text(&lock));
    ws
}

/// The repository's ci.yml.
fn workflow() -> String {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::read_to_string(repository.join(".github/workflows/ci.yml")).unwrap().replace("\r\n", "\n")
}

/// Runs `xtask boundary` in `ws`: it must find something, and its findings are returned.
fn boundary(ws: &Path) -> Vec<String> {
    let output = run(Command::new(env!("CARGO_BIN_EXE_lactose-xtask")).arg("boundary"), ws);
    assert_eq!(output.status.code(), Some(FINDINGS), "{}", text(&output));
    String::from_utf8_lossy(&output.stdout).lines().map(str::to_owned).collect()
}

#[test]
fn a_member_in_no_check_group_fails_boundary_and_prints_no_group() {
    // `lactose-four` is in no group.
    let groups = "base = [\"lactose-one\"]\nnet = [\"lactose-six\"]\nphysics = \
                  [\"lactose-two\"]\napp = \
                  [\"lactose-three\"]\nclient = [\"lactose-five\"]\n";
    let ws = scratch("check-groups-member", groups, &workflow());
    let found = boundary(&ws);
    let finding = "crates/four/Cargo.toml: `lactose-four` is in no group of [check_groups] in \
                   tools/xtask/ci-policy.toml, so no CI check job builds, lints or tests it; add \
                   it to one";
    assert!(found.iter().any(|line| line == finding), "{found:?}");
    // The repository's workflow runs every group, so it is not what failed.
    assert!(!found.iter().any(|line| line.starts_with(".github/workflows/ci.yml:")), "{found:?}");

    let xtask = env!("CARGO_BIN_EXE_lactose-xtask");
    let group = run(Command::new(xtask).args(["group", "base"]), &ws);
    assert_eq!(group.status.code(), Some(2), "{}", text(&group));
    assert!(group.stdout.is_empty(), "{}", text(&group));
    assert!(String::from_utf8_lossy(&group.stderr).contains(finding), "{}", text(&group));
}

#[test]
fn a_workflow_that_drops_a_group_on_one_platform_fails_boundary() {
    let groups = "base = [\"lactose-one\", \"lactose-five\"]\nnet = [\"lactose-six\"]\nphysics = \
                  [\"lactose-two\"]\napp = [\"lactose-three\"]\nclient = [\"lactose-four\"]\n";
    let workflow = workflow();
    let job = "          - { os: windows-latest, group: client }\n";
    assert_eq!(workflow.matches(job).count(), 1);
    let ws = scratch("check-groups-workflow", groups, &workflow.replace(job, ""));
    let found = boundary(&ws);
    let finding = ".github/workflows/ci.yml: the `check` job's matrix has no job on \
                   `windows-latest` that runs the group `client` of [check_groups], so its \
                   packages are not built, linted or tested there";
    assert!(found.iter().any(|line| line == finding), "{found:?}");
    assert!(!found.iter().any(|line| line.contains("in no group")), "{found:?}");

    // What a job of two groups is handed.
    let xtask = env!("CARGO_BIN_EXE_lactose-xtask");
    let group = run(Command::new(xtask).args(["group", "physics", "client"]), &ws);
    assert!(group.status.success(), "{}", text(&group));
    assert_eq!(String::from_utf8_lossy(&group.stdout).trim_end(), "-p lactose-two -p lactose-four");
}
