//! The package groups of CI's check jobs (`.github/workflows/ci.yml`): each check job builds,
//! lints and tests one group, on each platform, so that no one job builds the whole workspace's
//! tests (milestone 2 plan, decision 5.15). The groups are `[check_groups]` of the policy file,
//! and a job reads its group's packages from [`arguments`] at run time, so the table is the
//! only list.
//!
//! [`check`] fails a workspace package that is in no group, which no check job would build or
//! test, or in two, which two jobs would; an entry that names no workspace package; and a group
//! that names none, which as cargo arguments would select the whole workspace.
//!
//! [`check_workflow`] holds the workflow's `check` job to the table: a matrix that left a group
//! out on one platform, or a step that skipped one, would leave a group untested there while
//! every job passed, and the jobs' own lint and test steps cannot see that, since a group they
//! skip runs none of them. The matrix lists each platform's jobs, and a job may run several
//! groups, so a platform gives a group a job of its own only where its time asks for one.

use std::collections::BTreeMap;
use std::iter;

use crate::policy::Policy;
use crate::repo::Files;
use crate::workspace::Workspace;
use crate::{Finding, POLICY_FILE};

/// Checks that the groups divide the workspace's packages between them.
#[must_use]
pub fn check(policy: &Policy, ws: &Workspace) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut groups_of: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for group in &policy.check_groups {
        if group.packages.is_empty() {
            findings.push(Finding::new(
                POLICY_FILE,
                format!(
                    "[check_groups] `{}` lists no package, and as cargo arguments selects the \
                     whole workspace",
                    group.name
                ),
            ));
        }
        for name in &group.packages {
            let groups = groups_of.entry(name).or_default();
            if groups.contains(&group.name) {
                findings.push(Finding::new(
                    POLICY_FILE,
                    format!("[check_groups] `{}` lists `{name}` twice", group.name),
                ));
            } else {
                groups.push(group.name);
            }
            if ws.package(name).is_none() {
                findings.push(Finding::new(
                    POLICY_FILE,
                    format!(
                        "[check_groups] `{}` lists `{name}`, which is not a workspace package",
                        group.name
                    ),
                ));
            }
        }
    }
    for package in &ws.packages {
        let groups = groups_of.get(package.name.as_str()).map_or(&[][..], Vec::as_slice);
        let message = match groups {
            [_] => continue,
            [] => format!(
                "`{}` is in no group of [check_groups] in {POLICY_FILE}, so no CI check job \
                 builds, lints or tests it; add it to one",
                package.name
            ),
            _ => format!(
                "`{}` is in more than one group of [check_groups] in {POLICY_FILE} ({}), so \
                 more than one CI check job builds and tests it; keep it in one",
                package.name,
                groups.iter().map(|group| format!("`{group}`")).collect::<Vec<_>>().join(", ")
            ),
        };
        findings.push(Finding::new(package.manifest(), message));
    }
    findings
}

/// The cargo arguments that select the packages of the groups `names`, `-p <package>` each, the
/// groups in the order given and the packages of each in the table's, for a check job to pass to
/// clippy, nextest and the doc tests.
///
/// # Errors
/// If `names` is empty, repeats a name or holds one that no group has, or [`check`] finds
/// anything: a job must not test a division of the workspace that leaves a package out.
pub fn arguments(policy: &Policy, ws: &Workspace, names: &[&str]) -> Result<String, String> {
    let findings = check(policy, ws);
    if !findings.is_empty() {
        let lines: Vec<String> = findings.iter().map(ToString::to_string).collect();
        return Err(format!(
            "the check groups do not divide the workspace, so no group is printed:\n{}",
            lines.join("\n")
        ));
    }
    if names.is_empty() {
        return Err(
            "no group is named, which as cargo arguments selects the whole workspace".to_owned()
        );
    }
    let mut packages = Vec::new();
    for (at, name) in names.iter().enumerate() {
        if names[..at].contains(name) {
            return Err(format!("the check group `{name}` is named twice"));
        }
        let group =
            policy.check_groups.iter().find(|group| group.name == *name).ok_or_else(|| {
                let known: Vec<String> =
                    policy.check_groups.iter().map(|group| format!("`{}`", group.name)).collect();
                format!(
                    "no check group is called `{name}`; [check_groups] has {}",
                    known.join(", ")
                )
            })?;
        packages.extend(group.packages.iter().map(|package| format!("-p {package}")));
    }
    Ok(packages.join(" "))
}

/// The repository-relative path of the workflow whose `check` job runs the groups.
pub const WORKFLOW: &str = ".github/workflows/ci.yml";

/// The `check` job's keys before the jobs its matrix lists, with no condition or other key.
const HEAD: &str = "  check:\n    name: check (${{ matrix.os }}, ${{ matrix.group }})\n    \
     runs-on: ${{ matrix.os }}\n    \
     timeout-minutes: ${{ matrix.os == 'macos-latest' && 25 || 15 }}\n    \
     strategy:\n      fail-fast: false\n      \
     matrix:\n        include:\n";

/// The line between the matrix's jobs and the steps.
const STEPS: &str = "    steps:\n";

/// The platforms, on each of which the matrix's jobs run every group.
const PLATFORMS: [&str; 3] = ["ubuntu-latest", "windows-latest", "macos-latest"];

/// One job of the matrix: `- { os: <platform>, group: <group> }`, with `, with: <groups>` before
/// the brace where the job runs others too, one space between two. `group` names the job and
/// its cache.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Job<'a> {
    os: &'a str,
    groups: Vec<&'a str>,
}

impl<'a> Job<'a> {
    /// The job a line of the matrix lists; `None` if the line has any other form.
    fn parse(line: &'a str) -> Option<Self> {
        let keys = line.strip_prefix("          - { os: ")?.strip_suffix(" }")?;
        let (os, groups) = keys.split_once(", group: ")?;
        let groups: Vec<&str> = match groups.split_once(", with: ") {
            Some((group, with)) => iter::once(group).chain(with.split(' ')).collect(),
            None => vec![groups],
        };
        // One word each: anything more is a key or an expression this form does not hold. A
        // runner's name may have a dot, `ubuntu-24.04-arm`.
        let word = |name: &str| {
            !name.is_empty()
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
        };
        (word(os) && groups.iter().all(|group| word(group))).then_some(Self { os, groups })
    }
}

/// What a step hands its command for the group's packages.
const PACKAGES: &str = "${{ steps.group.outputs.packages }}";

/// Checks that the workflow's `check` job runs every group of the table once on each platform,
/// and that its Packages, Clippy, Test and Doctests steps hand each job its groups' packages
/// with no condition that names a group. The job's keys and each of those steps are compared as
/// whole text, whole-line comments dropped first, and a job its matrix lists has one form, so a
/// key added anywhere in one is a finding.
#[must_use]
pub fn check_workflow(policy: &Policy, files: &Files) -> Vec<Finding> {
    let Some(text) = files.text(WORKFLOW) else {
        return vec![Finding::new(
            WORKFLOW,
            "is missing; its `check` job runs the groups of [check_groups]".to_owned(),
        )];
    };
    let names: Vec<&str> = policy.check_groups.iter().map(|group| group.name).collect();
    misses(&names, &text).into_iter().map(|message| Finding::new(WORKFLOW, message)).collect()
}

/// The line `head` of `text` and every line after it that is blank or indented deeper than
/// `head`, so that a key added anywhere in a block is inside it; `None` unless `head` is
/// exactly one line of `text`. `text` holds no whole-line comment, which YAML would not end a
/// block at.
fn block(text: &str, head: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut at = lines.iter().enumerate().filter(|(_, line)| **line == head);
    let (Some((start, _)), None) = (at.next(), at.next()) else { return None };
    let indent = |line: &str| line.len() - line.trim_start().len();
    let end = lines[start + 1..]
        .iter()
        .position(|line| !line.trim().is_empty() && indent(line) <= indent(head))
        .map_or(lines.len(), |after| start + 1 + after);
    let block: String = lines[start..end].iter().map(|line| format!("{line}\n")).collect();
    Some(format!("{}\n", block.trim_end()))
}

/// What keeps the jobs of `matrix`, the lines under the check job's `include`, from running each
/// group of `names` in one job of each platform, as messages.
fn undivided(names: &[&str], matrix: &str) -> Vec<String> {
    let mut misses = Vec::new();
    let mut jobs = Vec::new();
    for line in matrix.lines().filter(|line| !line.trim().is_empty()) {
        match Job::parse(line) {
            Some(job) => jobs.push(job),
            None => misses.push(format!(
                "the `check` job's matrix lists `{}`, which is not of the form \
                 `- {{ os: <platform>, group: <group> }}`, with `, with: <groups>` before the \
                 brace for others in the same job",
                line.trim()
            )),
        }
    }
    for job in &jobs {
        if !PLATFORMS.contains(&job.os) {
            misses.push(format!(
                "the `check` job's matrix lists a job on `{}`, which is not one of the \
                 platforms {}",
                job.os,
                PLATFORMS.map(|os| format!("`{os}`")).join(", ")
            ));
        }
        for group in job.groups.iter().filter(|group| !names.contains(group)) {
            misses.push(format!(
                "the `check` job's matrix gives a job on `{}` the group `{group}`, which \
                 [check_groups] does not have",
                job.os
            ));
        }
    }
    for os in PLATFORMS {
        for name in names {
            let here = jobs.iter().filter(|job| job.os == os);
            match here.flat_map(|job| &job.groups).filter(|group| *group == name).count() {
                1 => {}
                0 => misses.push(format!(
                    "the `check` job's matrix has no job on `{os}` that runs the group `{name}` \
                     of [check_groups], so its packages are not built, linted or tested there"
                )),
                times => misses.push(format!(
                    "the `check` job's matrix runs the group `{name}` of [check_groups] {times} \
                     times on `{os}`; one job of a platform runs it"
                )),
            }
        }
    }
    misses
}

/// What the `check` job of `workflow` lacks for the groups `names` to be tested, as messages.
fn misses(names: &[&str], workflow: &str) -> Vec<String> {
    // A whole-line comment would end a block early, and a key after it would go unread. The
    // lines of a `run: |` block that start with `#` are shell comments, so none is lost.
    let workflow: String = workflow
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .map(|line| format!("{line}\n"))
        .collect();
    let Some(job) = block(&workflow, "  check:") else {
        return vec![
            "has no one `check` job, so no job runs the groups of [check_groups]".to_owned(),
        ];
    };
    // After the matrix's jobs, only the steps' lines, each indented deeper than the job's keys.
    let parts = job.strip_prefix(HEAD).and_then(|rest| rest.split_once(STEPS));
    let parts = parts.filter(|(_, steps)| {
        steps.lines().all(|line| line.trim().is_empty() || line.starts_with("      "))
    });
    let Some((matrix, steps)) = parts else {
        return vec![
            "the `check` job's keys are not exactly those that run each job its matrix lists \
             under `include`, with no `exclude`, condition or other key \
             (tools/xtask/src/check_groups.rs holds the text)"
                .to_owned(),
        ];
    };
    let mut misses = undivided(names, matrix);
    let expected = [
        (
            "Packages",
            "      - name: Packages\n        id: group\n        shell: bash\n        env:\n          \
             GROUP: ${{ matrix.group }}\n          WITH: ${{ matrix.with }}\n        run: |\n          \
             packages=$(cargo xtask group \"$GROUP\" $WITH)\n          \
             echo \"packages=$packages\" >> \"$GITHUB_OUTPUT\"\n"
                .to_owned(),
        ),
        (
            "Clippy",
            format!(
                "      - name: Clippy\n        if: matrix.os != 'windows-latest'\n        run: \
                 cargo clippy {PACKAGES} --all-targets --locked -- -D warnings\n"
            ),
        ),
        (
            "Test",
            format!(
                "      - name: Test\n        run: cargo nextest run {PACKAGES} --locked \
                 --no-tests=pass\n"
            ),
        ),
        (
            "Doctests",
            format!("      - name: Doctests\n        run: cargo test --doc {PACKAGES} --locked\n"),
        ),
    ];
    for (name, text) in expected {
        if block(steps, &format!("      - name: {name}")).as_deref() != Some(text.as_str()) {
            misses.push(format!(
                "the `check` job's step `{name}` is not exactly the one that hands each job \
                 its groups' packages, with no condition or other key (tools/xtask/src/check_groups.rs \
                 holds the text)"
            ));
        }
    }
    misses
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::CheckGroup;
    use crate::workspace::fixture::{package, workspace};

    /// A workspace of `names`, each a package with no edges.
    fn members(names: &[&str]) -> Workspace {
        workspace(names.iter().map(|name| package(name, &[])).collect())
    }

    /// A policy with only two groups set.
    fn groups(first: &[&str], second: &[&str]) -> Policy {
        let group = |name, packages: &[&str]| CheckGroup {
            name,
            packages: packages.iter().map(|package| (*package).to_owned()).collect(),
        };
        Policy {
            check_groups: vec![group("base", first), group("physics", second)],
            ..Policy::default()
        }
    }

    fn run(policy: &Policy, ws: &Workspace) -> Vec<String> {
        check(policy, ws).iter().map(ToString::to_string).collect()
    }

    #[test]
    fn groups_that_divide_the_workspace_pass_and_print_their_packages() {
        let ws = members(&["lactose-core", "lactose-math", "lactose-sim"]);
        let policy = groups(&["lactose-math", "lactose-core"], &["lactose-sim"]);
        assert_eq!(run(&policy, &ws), [] as [&str; 0]);
        assert_eq!(arguments(&policy, &ws, &["base"]).unwrap(), "-p lactose-math -p lactose-core");
        assert_eq!(arguments(&policy, &ws, &["physics"]).unwrap(), "-p lactose-sim");
        // A job that runs two groups.
        assert_eq!(
            arguments(&policy, &ws, &["base", "physics"]).unwrap(),
            "-p lactose-math -p lactose-core -p lactose-sim"
        );
    }

    #[test]
    fn a_package_in_no_group_fails_the_check() {
        // A crate a later lane adds and leaves out of the table: no check job would build,
        // lint or test it.
        let ws = members(&["lactose-core", "lactose-new", "lactose-sim"]);
        let policy = groups(&["lactose-core"], &["lactose-sim"]);
        assert_eq!(
            run(&policy, &ws),
            ["crates/new/Cargo.toml: `lactose-new` is in no group of [check_groups] in \
              tools/xtask/ci-policy.toml, so no CI check job builds, lints or tests it; add it \
              to one"]
        );
        let refused = arguments(&policy, &ws, &["base"]).unwrap_err();
        assert!(refused.contains("`lactose-new` is in no group"), "{refused}");
    }

    #[test]
    fn a_package_in_two_groups_or_twice_in_one_is_reported() {
        let ws = members(&["lactose-core", "lactose-sim"]);
        let policy = groups(&["lactose-core", "lactose-sim"], &["lactose-sim", "lactose-sim"]);
        assert_eq!(
            run(&policy, &ws),
            [
                "tools/xtask/ci-policy.toml: [check_groups] `physics` lists `lactose-sim` \
                 twice",
                "crates/sim/Cargo.toml: `lactose-sim` is in more than one group of \
                 [check_groups] in tools/xtask/ci-policy.toml (`base`, `physics`), so \
                 more than one CI check job builds and tests it; keep it in one",
            ]
        );
    }

    #[test]
    fn an_entry_that_names_no_package_and_an_empty_group_are_reported() {
        let ws = members(&["lactose-core"]);
        let policy = groups(&["lactose-core", "lactose-gone"], &[]);
        assert_eq!(
            run(&policy, &ws),
            [
                "tools/xtask/ci-policy.toml: [check_groups] `base` lists `lactose-gone`, \
                 which is not a workspace package",
                "tools/xtask/ci-policy.toml: [check_groups] `physics` lists no package, and \
                 as cargo arguments selects the whole workspace",
            ]
        );
        assert!(arguments(&policy, &ws, &["physics"]).is_err());
    }

    #[test]
    fn an_unknown_group_a_repeated_one_and_none_are_refused() {
        let ws = members(&["lactose-core", "lactose-sim"]);
        let policy = groups(&["lactose-core"], &["lactose-sim"]);
        assert_eq!(
            arguments(&policy, &ws, &["base", "rest"]).unwrap_err(),
            "no check group is called `rest`; [check_groups] has `base`, `physics`"
        );
        assert_eq!(
            arguments(&policy, &ws, &["base", "base"]).unwrap_err(),
            "the check group `base` is named twice"
        );
        assert_eq!(
            arguments(&policy, &ws, &[]).unwrap_err(),
            "no group is named, which as cargo arguments selects the whole workspace"
        );
    }

    #[test]
    fn the_checked_in_groups_name_every_package_once() {
        // The real division is checked against the real workspace by `cargo xtask boundary`;
        // here, only that no name is in the table twice.
        let policy = Policy::parse(include_str!("../ci-policy.toml")).unwrap();
        let names: Vec<&str> = policy.check_groups.iter().map(|group| group.name).collect();
        assert_eq!(names, ["base", "net", "physics", "app", "client"]);
        let mut all: Vec<&String> =
            policy.check_groups.iter().flat_map(|group| &group.packages).collect();
        let listed = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), listed);
    }

    #[test]
    fn the_workflow_runs_every_group_and_hands_each_step_its_packages() {
        let policy = Policy::parse(include_str!("../ci-policy.toml")).unwrap();
        let mut files = Files::default();
        files.insert(WORKFLOW, include_str!("../../../.github/workflows/ci.yml"));
        assert_eq!(check_workflow(&policy, &files), []);
    }

    #[test]
    fn a_missing_workflow_is_reported() {
        let policy = Policy::parse(include_str!("../ci-policy.toml")).unwrap();
        let found: Vec<String> =
            check_workflow(&policy, &Files::default()).iter().map(ToString::to_string).collect();
        assert_eq!(
            found,
            [".github/workflows/ci.yml: is missing; its `check` job runs the groups of \
              [check_groups]"]
        );
    }

    #[test]
    fn a_workflow_that_leaves_a_group_untested_fails() {
        let workflow = include_str!("../../../.github/workflows/ci.yml");
        let edited = |old: &str, new: &str| {
            assert_eq!(workflow.matches(old).count(), 1, "{old}");
            workflow.replace(old, new)
        };
        let test = format!("        run: cargo nextest run {PACKAGES} --locked --no-tests=pass\n");
        let doctests = format!("        run: cargo test --doc {PACKAGES} --locked\n");
        // The check job's last lines: the release step, which only that job conditions on a
        // group.
        let last = "        if: matrix.os != 'windows-latest' && matrix.group == 'base'\n        \
                    run: cargo nextest run -p lactose-math -p lactose-input -p lactose-input-host \
                    -p lactose-net --release --locked\n";
        let physics_on_hold = "    continue-on-error: ${{ matrix.group == 'physics' }}\n";
        let client = "          - { os: windows-latest, group: client }\n";
        let cases = [
            ("the matrix leaves a group out on one platform", edited(client, "")),
            (
                "a job of one platform does not run one of its other groups",
                edited(
                    "{ os: ubuntu-latest, group: physics, with: app client }",
                    "{ os: ubuntu-latest, group: physics, with: client }",
                ),
            ),
            ("a platform runs a group in two jobs", edited(client, &format!("{client}{client}"))),
            (
                "a platform runs a group alone and with another",
                edited(
                    "{ os: windows-latest, group: physics }",
                    "{ os: windows-latest, group: physics, with: client }",
                ),
            ),
            (
                "a job whose platform is another's",
                edited(client, "          - { os: windows-2022, group: client }\n"),
            ),
            (
                "a job whose group is an expression",
                edited(
                    client,
                    "          - { os: windows-latest, group: '${{ inputs.group }}' }\n",
                ),
            ),
            (
                "a condition before a step's run",
                edited(
                    &format!("      - name: Test\n{test}"),
                    &format!("      - name: Test\n        if: matrix.group != 'base'\n{test}"),
                ),
            ),
            (
                "a condition after a step's run",
                edited(&doctests, &format!("{doctests}        if: matrix.group == 'base'\n")),
            ),
            (
                "a step's condition after a comment at the steps' indent",
                edited(
                    &test,
                    &format!(
                        "{test}      # Only base's tests need the whole run.\n        \
                         if: matrix.group == 'base'\n"
                    ),
                ),
            ),
            (
                "a step's keys between comments",
                edited(
                    &doctests,
                    &format!(
                        "{doctests}      # doc tests may fail on physics\n        \
                         continue-on-error: true\n      # and are skipped there\n        \
                         if: matrix.group != 'physics'\n"
                    ),
                ),
            ),
            (
                "a matrix exclusion",
                edited(
                    client,
                    &format!(
                        "{client}        exclude:\n          \
                         - {{ os: windows-latest, group: physics }}\n"
                    ),
                ),
            ),
            (
                "a matrix axis beside the jobs",
                edited(client, &format!("{client}        os: [ubuntu-latest]\n")),
            ),
            ("a job key after its steps", edited(last, &format!("{last}{physics_on_hold}"))),
            (
                "a job key after a comment at the jobs' indent",
                edited(last, &format!("{last}  # the physics half is on hold\n{physics_on_hold}")),
            ),
            (
                "one group's packages for every job",
                edited("GROUP: ${{ matrix.group }}", "GROUP: base"),
            ),
            (
                "the other groups' packages that no job is handed",
                edited("$(cargo xtask group \"$GROUP\" $WITH)", "$(cargo xtask group \"$GROUP\")"),
            ),
        ];
        let names = ["base", "net", "physics", "app", "client"];
        assert_eq!(misses(&names, workflow), [] as [&str; 0]);
        for (case, text) in &cases {
            assert!(!misses(&names, text).is_empty(), "{case}");
        }
        assert_eq!(
            misses(&names, &cases[0].1),
            ["the `check` job's matrix has no job on `windows-latest` that runs the group \
              `client` of [check_groups], so its packages are not built, linted or tested there"]
        );
        // A platform with a dot in its name is an unknown one, not a line of another form.
        let arm = "          - { os: ubuntu-24.04-arm, group: client }\n";
        assert_eq!(
            misses(&names, &edited(client, &format!("{client}{arm}"))),
            ["the `check` job's matrix lists a job on `ubuntu-24.04-arm`, which is not one of \
              the platforms `ubuntu-latest`, `windows-latest`, `macos-latest`"]
        );
        // A group in the policy that no job of the matrix runs, and one the policy lost.
        let missed = misses(&["base", "net", "physics", "app", "client", "rest"], workflow);
        assert_eq!(missed.len(), PLATFORMS.len(), "{missed:?}");
        assert!(missed.iter().all(|miss| miss.contains("`rest`")), "{missed:?}");
        let gone = misses(&["base", "net", "physics", "app"], workflow);
        assert_eq!(gone.len(), PLATFORMS.len(), "{gone:?}");
        assert!(gone.iter().all(|miss| miss.contains("the group `client`")), "{gone:?}");
    }
}
