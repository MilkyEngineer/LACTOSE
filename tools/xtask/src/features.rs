//! The feature-tree comparison of architecture section 8.3.
//!
//! Cargo resolves features per build, so two binaries can compile the same boundary crate
//! with different features and stop agreeing on simulation results. For every root package
//! (each shipped binary and each harness package) and every platform CI builds for, this
//! module takes the resolved dependency tree, keeps the boundary crates and everything they
//! depend on, and requires the result to agree across roots. Across the shipped binaries
//! (`[feature_roots]`) it must be identical: the same packages, at the same versions, with
//! the same features. A harness package that is not a shipped binary is held to its shared
//! packages only: every package name its tree has in common with another root's must be at
//! the same versions with the same features (a version split is a difference), but its tree
//! may hold packages another lacks and lack packages another holds. Two harness packages always differ by membership (each holds itself and
//! its own dev-dependencies, which no other tree reaches), and a feature difference in a
//! package both compile is what would make them disagree on a simulation result.
//!
//! The tree is read from `cargo tree --format "{p}|{f}"`, which prints the resolved feature
//! list of every package. It carries the same information as the feature nodes of
//! `cargo tree -e features` in a form that is compared per package.
//!
//! A package can be compiled twice in one build, once for the target and once for the host
//! (as a build-dependency or below a proc macro), with different features each time. The two
//! are compared separately. A harness package's tree includes its dev-dependencies, because
//! a test build compiles them and they take part in feature resolution.
//!
//! Two readings keep the comparison to what compiles differently. A `default` feature whose
//! every feature is on anyway is dropped from the list before comparing ([`fold_defaults`]),
//! which holds only while no boundary package reads `default` itself; [`default_readers`]
//! checks that.
//! Between harness trees, a host package both hold at a common version is compared at the
//! versions both hold, so a proc macro's own `syn` 2 beside the workspace's `syn` 3 is not a
//! split; a target package is compared at all its versions.
//!
//! Agreement is not enough where a dependency's features decide what a result is: each tree
//! must also compile such a package for the target with the feature [`missing_required`]
//! names for it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use crate::workspace::Workspace;
use crate::{Finding, POLICY_FILE};

/// The platforms CI builds for. Each has its own feature resolution.
pub const TRIPLES: [&str; 4] = [
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-apple-darwin",
];

/// What a package of the tree is compiled for.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Built {
    /// For the platform the binary runs on.
    Target,
    /// For the build machine: a build-dependency, a proc macro, or anything below either.
    Host,
}

/// The packages of one root's boundary tree: (`name version`, what it is built for) to the
/// feature lists it is compiled with. There is one list unless cargo printed the package
/// with different features in the same role, which is itself worth seeing in a finding.
pub type BoundaryTree = BTreeMap<(String, Built), BTreeSet<String>>;

/// The section of a package's dependencies that the following lines belong to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Normal,
    Build,
    Dev,
}

/// One line of the tree: a package, or the header of a dependency section.
enum Line {
    Package { depth: usize, name: String, package: String, features: String, proc_macro: bool },
    Header { depth: usize, section: Section },
}

fn parse_line(line: &str) -> Result<Line, String> {
    let bad = || format!("unexpected `cargo tree` line: `{line}`");
    // Each level of the tree is drawn with four characters.
    let drawn = line.chars().take_while(|c| matches!(c, '│' | '├' | '└' | '─' | ' ')).count();
    let depth = drawn / 4;
    let rest: String = line.chars().skip(drawn).collect();
    if rest.starts_with('[') {
        let section = match rest.as_str() {
            "[build-dependencies]" => Section::Build,
            "[dev-dependencies]" => Section::Dev,
            _ => return Err(bad()),
        };
        return Ok(Line::Header { depth, section });
    }
    let rest = rest.strip_suffix(" (*)").unwrap_or(&rest);
    let (package, features) = rest.rsplit_once('|').ok_or_else(bad)?;
    let mut words = package.split_whitespace();
    let name = words.next().ok_or_else(bad)?;
    let version = words.next().filter(|v| v.starts_with('v')).ok_or_else(bad)?;
    Ok(Line::Package {
        depth,
        name: name.to_owned(),
        package: format!("{name} {version}"),
        features: features.trim().to_owned(),
        proc_macro: package.contains("(proc-macro)"),
    })
}

/// A node of the tree: a package in one role with one feature list.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Node {
    name: String,
    package: String,
    built: Built,
    features: String,
}

/// Reduces the output of [`dump`] to the boundary crates and everything they depend on.
///
/// # Errors
/// If a line is not in the format [`dump`] asks cargo for.
pub fn boundary_tree(
    tree: &str,
    in_boundary: &dyn Fn(&str) -> bool,
) -> Result<BoundaryTree, String> {
    // A repeated package is printed once with its dependencies and afterwards as a `(*)`
    // line without them, so edges are collected per node and not per line.
    let mut children: BTreeMap<Node, BTreeSet<Node>> = BTreeMap::new();
    // The node at each depth of the current path, and the section its next children are in.
    let mut path: Vec<(Node, Section)> = Vec::new();
    for line in tree.lines().filter(|line| !line.trim().is_empty()) {
        match parse_line(line)? {
            Line::Header { depth, section } => {
                path.truncate(depth + 1);
                let (_, current) = path
                    .last_mut()
                    .ok_or_else(|| format!("section header with no package: `{line}`"))?;
                *current = section;
            }
            Line::Package { depth, name, package, features, proc_macro } => {
                path.truncate(depth);
                let built = match path.last() {
                    Some((parent, section))
                        if parent.built == Built::Host || *section == Section::Build =>
                    {
                        Built::Host
                    }
                    _ if proc_macro => Built::Host,
                    _ => Built::Target,
                };
                let node = Node { name, package, built, features };
                if let Some((parent, _)) = path.last() {
                    children.entry(parent.clone()).or_default().insert(node.clone());
                }
                children.entry(node.clone()).or_default();
                path.push((node, Section::Normal));
            }
        }
    }

    let mut reached: BTreeSet<&Node> = BTreeSet::new();
    let mut pending: Vec<&Node> = children.keys().filter(|node| in_boundary(&node.name)).collect();
    while let Some(node) = pending.pop() {
        if reached.insert(node) {
            pending.extend(children.get(node).into_iter().flatten());
        }
    }
    let mut result = BoundaryTree::new();
    for node in reached {
        result
            .entry((node.package.clone(), node.built))
            .or_default()
            .insert(format!("[{}]", node.features.replace(',', ", ")));
    }
    Ok(result)
}

/// Drops `default` from every feature list that already holds each feature `default` turns
/// on, so `[default, std]` and `[std]` compare equal when `default = ["std"]` (or
/// `default = []`): the feature adds nothing to that build. A `default` that turns on a
/// dependency (`dep:` or `/`), or a package with no entry in `defaults`, is kept.
///
/// That holds only if the package's code never tests `default` itself, through
/// `cfg(feature = "default")` or a build script's `CARGO_FEATURE_DEFAULT` or
/// `CARGO_CFG_FEATURE`: then the
/// feature changes the build whatever it turns on. `cargo xtask features` fails on any
/// boundary package whose sources do ([`default_readers`]).
#[must_use]
pub fn fold_defaults(tree: BoundaryTree, defaults: &BTreeMap<String, Vec<String>>) -> BoundaryTree {
    tree.into_iter()
        .map(|((package, built), lists)| {
            let folded = lists
                .into_iter()
                .map(|list| {
                    let features: Vec<&str> = list
                        .trim_start_matches('[')
                        .trim_end_matches(']')
                        .split(", ")
                        .filter(|f| !f.is_empty())
                        .collect();
                    let redundant = defaults.get(&package).is_some_and(|turned_on| {
                        turned_on
                            .iter()
                            .all(|f| !f.contains([':', '/']) && features.contains(&f.as_str()))
                    });
                    if !redundant || !features.contains(&"default") {
                        return list;
                    }
                    let kept: Vec<&str> =
                        features.into_iter().filter(|f| *f != "default").collect();
                    format!("[{}]", kept.join(", "))
                })
                .collect();
            ((package, built), folded)
        })
        .collect()
}

/// The packages among `packages` (`name vX.Y.Z`) whose Rust sources test their `default`
/// feature, as a `feature = "default"` cfg (any spacing), the `CARGO_FEATURE_DEFAULT`
/// variable or the `CARGO_CFG_FEATURE` list a build script is given (which names `default`
/// whenever it is on), one finding per file: [`fold_defaults`] would hide a difference those
/// packages compile. `dirs` holds each package's directory; every `.rs` file below it is
/// read except under the package's own top-level `target` directory and any `.git`. A
/// package without a directory is skipped. A file under `root` is reported relative to it,
/// any other by its full path.
///
/// # Errors
/// If a directory or a file cannot be read.
pub fn default_readers(
    root: &Path,
    packages: &BTreeSet<String>,
    dirs: &BTreeMap<String, String>,
) -> Result<Vec<Finding>, String> {
    let mut findings = Vec::new();
    for package in packages {
        let Some(dir) = dirs.get(package) else { continue };
        let mut files = Vec::new();
        let dir = Path::new(dir);
        rust_files(dir, &dir.join("target"), &mut files)?;
        for file in files {
            let text = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            if reads_default(&String::from_utf8_lossy(&text)) {
                let path = file.strip_prefix(root).unwrap_or(&file);
                findings.push(Finding::new(
                    path.to_string_lossy().replace('\\', "/"),
                    format!(
                        "`{package}` is in the determinism boundary and tests its own `default` \
                         feature, so folding `default` (architecture section 8.3) could hide \
                         a difference in what it compiles"
                    ),
                ));
            }
        }
    }
    Ok(findings)
}

/// Whether Rust source `text` tests the `default` feature.
fn reads_default(text: &str) -> bool {
    let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    ["feature=\"default\"", "CARGO_FEATURE_DEFAULT", "CARGO_CFG_FEATURE"]
        .iter()
        .any(|pattern| squeezed.contains(pattern))
}

/// Every `.rs` file below `dir`, sorted, outside the build output `output` and any `.git`. A
/// `target` directory elsewhere is a source directory like any other.
fn rust_files(
    dir: &Path,
    output: &Path,
    files: &mut Vec<std::path::PathBuf>,
) -> Result<(), String> {
    let mut entries = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let kind = entry.file_type().map_err(|e| format!("{}: {e}", path.display()))?;
        let name = entry.file_name();
        if kind.is_dir() && path != output && name != ".git" {
            rust_files(&path, output, files)?;
        } else if kind.is_file() && path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }
    Ok(())
}

/// One root of the comparison: the path to report against (the root package's manifest),
/// its boundary tree, and whether its membership is compared too.
pub struct Root {
    /// The root package's manifest.
    pub path: String,
    /// Its boundary tree on the platform being compared.
    pub tree: BoundaryTree,
    /// A shipped binary (`[feature_roots]`): its tree must be identical to every other
    /// shipped binary's. A harness package that is not one is compared on shared packages.
    pub full: bool,
}

/// Compares the roots' boundary trees for one platform. The shipped binaries are compared
/// in full against the first of them; each harness package is compared against every root
/// before it, on the packages both trees hold.
#[must_use]
pub fn compare(triple: &str, roots: &[Root]) -> Vec<Finding> {
    let mut findings = Vec::new();
    let full: Vec<&Root> = roots.iter().filter(|root| root.full).collect();
    if let Some((reference, others)) = full.split_first() {
        for root in others {
            differences(triple, root, reference, true, &mut findings);
        }
    }
    for (index, root) in roots.iter().enumerate().filter(|(_, root)| !root.full) {
        for reference in &roots[..index] {
            differences(triple, root, reference, false, &mut findings);
        }
    }
    findings
}

/// The packages that differ between `root` and `reference`. With `membership`, every
/// package of either tree, by name and version, and its feature lists. Without, every
/// package name both trees hold, compared by its versions and their feature lists together,
/// so a version split between two harness trees is a difference rather than two packages
/// each tree lacks.
fn differences(
    triple: &str,
    root: &Root,
    reference: &Root,
    membership: bool,
    findings: &mut Vec<Finding>,
) {
    if !membership {
        shared_differences(triple, root, reference, findings);
        return;
    }
    let describe = |features: Option<&BTreeSet<String>>| match features {
        Some(lists) => lists.iter().cloned().collect::<Vec<_>>().join(" and "),
        None => "absent".to_owned(),
    };
    let packages: BTreeSet<&(String, Built)> =
        reference.tree.keys().chain(root.tree.keys()).collect();
    for key in packages {
        let (here, there) = (root.tree.get(key), reference.tree.get(key));
        if here != there {
            let (package, built) = key;
            let role = if *built == Built::Host { "host" } else { "target" };
            findings.push(Finding::new(
                &root.path,
                format!(
                    "on {triple}, boundary dependency `{package}` ({role}) is {} here but {} \
                     for {}; every build must compile the boundary identically",
                    describe(here),
                    describe(there),
                    reference.path
                ),
            ));
        }
    }
}

/// A tree by package name: (name, what it is built for) to its versions, each with its
/// feature lists, as `v1.2.3 [a, b]`.
fn by_name(tree: &BoundaryTree) -> BTreeMap<(&str, Built), BTreeSet<String>> {
    let mut names: BTreeMap<(&str, Built), BTreeSet<String>> = BTreeMap::new();
    for ((package, built), lists) in tree {
        let (name, version) = package.split_once(' ').unwrap_or((package, ""));
        let entry = names.entry((name, *built)).or_default();
        entry.extend(lists.iter().map(|features| format!("{version} {features}")));
    }
    names
}

/// The package names both trees hold whose versions or feature lists differ.
///
/// A host package both trees hold at some common version is compared at the versions both
/// hold: a further version of a build-time crate (`syn` 2 beside `syn` 3) belongs to a proc
/// macro or build script only one tree has, and what that one emits is compared as the crate
/// it is compiled into. Target packages are compared at all their versions.
fn shared_differences(triple: &str, root: &Root, reference: &Root, findings: &mut Vec<Finding>) {
    let (here, there) = (by_name(&root.tree), by_name(&reference.tree));
    let version =
        |entry: &String| entry.split_once(' ').map_or(String::new(), |(v, _)| v.to_owned());
    for (key, ours) in &here {
        let Some(theirs) = there.get(key) else { continue };
        let (mut ours, mut theirs) = (ours.clone(), theirs.clone());
        if key.1 == Built::Host {
            let mine: BTreeSet<String> = ours.iter().map(version).collect();
            let common: BTreeSet<String> =
                theirs.iter().map(version).filter(|v| mine.contains(v)).collect();
            if !common.is_empty() {
                ours.retain(|entry| common.contains(&version(entry)));
                theirs.retain(|entry| common.contains(&version(entry)));
            }
        }
        if ours != theirs {
            let (name, built) = key;
            let role = if *built == Built::Host { "host" } else { "target" };
            let describe =
                |set: &BTreeSet<String>| set.iter().cloned().collect::<Vec<_>>().join(" and ");
            findings.push(Finding::new(
                &root.path,
                format!(
                    "on {triple}, boundary dependency `{name}` ({role}) is {} here but {} for {}; \
                     every build must compile the boundary identically",
                    describe(&ours),
                    describe(&theirs),
                    reference.path
                ),
            ));
        }
    }
}

/// Features a boundary dependency is compiled with in every build that resolves it, as
/// (package name, feature, the decision that requires it). D119: without `scalar-math`,
/// glam's `Vec3A` and `Vec4` take their `min` and `max` from the SIMD instructions of the
/// target (`minps`/`maxps`, `vminq`/`vmaxq`), which treat NaN differently; with it, from
/// compare-and-select. D105: without `libm`, its transcendentals are the platform's float
/// library; with it, the one pinned `libm` crate.
const REQUIRED_FEATURES: [(&str, &str, &str); 2] =
    [("glam", "scalar-math", "D119"), ("glam", "libm", "D105")];

/// Each feature list of `root`'s boundary tree, for a package built for the target, that
/// lacks a feature `REQUIRED_FEATURES` names for the package.
#[must_use]
pub fn missing_required(triple: &str, root: &Root) -> Vec<Finding> {
    let mut findings = Vec::new();
    for ((package, built), lists) in &root.tree {
        if *built != Built::Target {
            continue;
        }
        let name = package.split_once(' ').map_or(package.as_str(), |(name, _)| name);
        for (_, feature, decision) in
            REQUIRED_FEATURES.iter().filter(|(required, ..)| *required == name)
        {
            // A list is printed `[a, b]`.
            let lacks = |list: &&String| {
                !list.trim_matches(['[', ']']).split(", ").any(|listed| listed == *feature)
            };
            for list in lists.iter().filter(lacks) {
                findings.push(Finding::new(
                    &root.path,
                    format!(
                        "on {triple}, boundary dependency `{package}` is compiled with {list}, \
                         without `{feature}`; every build of the boundary compiles it with \
                         `{feature}` ({decision})"
                    ),
                ));
            }
        }
    }
    findings
}

/// Shipped binaries that the comparison would silently skip: workspace packages named
/// `lactose-app-*` that are not among `roots`, the packages of `[feature_roots]`.
#[must_use]
pub fn unlisted_binaries(ws: &Workspace, roots: &[String]) -> Vec<Finding> {
    ws.packages
        .iter()
        .filter(|p| p.name.starts_with("lactose-app-") && !roots.contains(&p.name))
        .map(|p| {
            Finding::new(
                p.manifest(),
                format!(
                    "`{}` is a shipped binary but is not in [feature_roots] in {POLICY_FILE}, so \
                     its boundary feature tree is compared with nothing",
                    p.name
                ),
            )
        })
        .collect()
}

/// The crate whose `loom` feature swaps the executor's primitives for loom's.
const LOOM_OWNER: &str = "lactose-task";

/// The other packages that may name loom, each as an optional dependency that only its own
/// feature `loom = ["dep:loom"]` turns on. The feature builds the package's loom models of a
/// lock it ships and changes nothing it ships.
const LOOM_MODELS: &[&str] = &["lactose-input-host", "lactose-net-host", "lactose-renderer"];

/// Features unify across a build, so one package turning on `lactose-task/loom` would switch
/// every executor in that build to loom's primitives, which panic outside a model. No
/// workspace package but `lactose-task` names loom: no dependency on it, under any rename,
/// no dependency declaration or feature that turns on a feature named `loom`, and no feature
/// of that name, except that each package of [`LOOM_MODELS`] may have an optional dependency
/// on loom under its own name and the feature `loom = ["dep:loom"]`, and nothing more. Read
/// from `cargo metadata`, so a comment is not a use.
#[must_use]
pub fn loom_users(ws: &Workspace) -> Vec<Finding> {
    let mut findings = Vec::new();
    for package in ws.packages.iter().filter(|p| p.name != LOOM_OWNER) {
        let models = LOOM_MODELS.contains(&package.name.as_str());
        let mut report = |what: String| {
            findings.push(Finding::new(
                package.manifest(),
                format!(
                    "`{}` {what}; only {LOOM_OWNER} names loom, since a feature turned on in one \
                     build turns its executor into loom's model everywhere (except the optional \
                     dependency and `loom = [\"dep:loom\"]` of a package that builds its own \
                     loom models: {})",
                    package.name,
                    LOOM_MODELS.join(", "),
                ),
            ));
        };
        for dep in &package.deps {
            if dep.name == "loom" && !(models && dep.optional && dep.key() == "loom") {
                report(format!("depends on loom (as `{}`)", dep.key()));
            }
            if dep.features.iter().any(|feature| feature == "loom") {
                report(format!("turns on the `loom` feature of `{}`", dep.name));
            }
        }
        for (feature, values) in &package.features {
            let excepted = models && feature == "loom" && values == &["dep:loom"];
            if excepted {
                continue;
            }
            if feature == "loom" {
                report(format!("has a feature named `loom` ({values:?})"));
            }
            for value in values.iter().filter(|value| names_loom(value)) {
                report(format!("has the feature `{feature}` turn on `{value}`"));
            }
        }
    }
    findings
}

/// Whether a `[features]` value names loom: the dependency (`loom`, `dep:loom`, `loom/x`,
/// `loom?/x`) or a feature named `loom` of a dependency (`x/loom`, `x?/loom`).
fn names_loom(value: &str) -> bool {
    let value = value.strip_prefix("dep:").unwrap_or(value);
    match value.split_once('/') {
        Some((dep, feature)) => dep.trim_end_matches('?') == "loom" || feature == "loom",
        None => value == "loom",
    }
}

/// Runs `cargo tree` for `package` as built for `triple`, over normal and build edges and,
/// if `dev` is set, dev edges too.
///
/// # Errors
/// If cargo cannot be run or fails.
pub fn dump(
    cargo: &str,
    dir: &Path,
    package: &str,
    triple: &str,
    dev: bool,
) -> Result<String, String> {
    let edges = if dev { "normal,build,dev" } else { "normal,build" };
    let output = Command::new(cargo)
        .args(["tree", "--locked", "--package", package])
        .args(["--edges", edges, "--target", triple])
        // Never coloured: CI sets `CARGO_TERM_COLOR=always`, and a colour code is not a tree
        // character.
        .args(["--format", "{p}|{f}", "--color", "never"])
        .current_dir(dir)
        .output()
        .map_err(|e| format!("cannot run `{cargo} tree`: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`{cargo} tree --package {package} --target {triple}` failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::fixture::{package, workspace};

    fn boundary(name: &str) -> bool {
        name == "lactose-core" || name == "lactose-math"
    }

    /// The server: `core` with bytemuck's derive, `math` with libm and a build script.
    const SERVER: &str = "\
lactose-app-server v0.0.0 (/ws/crates/app-server)|
├── lactose-core v0.0.0 (/ws/crates/core)|
│   └── bytemuck v1.25.2|bytemuck_derive,derive
│       └── bytemuck_derive v1.12.1 (proc-macro)|
│           └── syn v3.0.6|default,derive
├── lactose-math v0.0.0 (/ws/crates/math)|
│   ├── lactose-core v0.0.0 (/ws/crates/core)| (*)
│   └── libm v0.2.16|default
│   [build-dependencies]
│   └── cfg-if v1.0.4|
└── lactose-net v0.0.0 (/ws/crates/net)|
    └── tracing v0.1.44|std
";

    fn tree(text: &str) -> BoundaryTree {
        boundary_tree(text, &boundary).unwrap()
    }

    fn roots(server: &str, client: &str) -> [Root; 2] {
        [
            Root {
                path: "crates/app-server/Cargo.toml".to_owned(),
                tree: tree(server),
                full: true,
            },
            Root {
                path: "crates/app-client/Cargo.toml".to_owned(),
                tree: tree(client),
                full: true,
            },
        ]
    }

    fn boundary_three(name: &str) -> bool {
        ["lactose-core", "lactose-math", "lactose-sim", "lactose-physics-api"].contains(&name)
    }

    /// Two harness packages as the workspace has them: `sim` with a dev-dependency of its
    /// own, and `physics-api`, which depends on `sim` and holds itself.
    const SIM: &str = "\
lactose-sim v0.0.0 (/ws/crates/sim)|
├── lactose-core v0.0.0 (/ws/crates/core)|
│   └── bytemuck v1.25.2|bytemuck_derive,derive
├── lactose-math v0.0.0 (/ws/crates/math)|
│   └── libm v0.2.16|arch
[dev-dependencies]
└── xxhash-rust v0.8.19|xxh64
";
    const PHYSICS: &str = "\
lactose-physics-api v0.0.0 (/ws/crates/physics-api)|
├── lactose-core v0.0.0 (/ws/crates/core)|
│   └── bytemuck v1.25.2|bytemuck_derive,derive
└── lactose-sim v0.0.0 (/ws/crates/sim)|
    ├── lactose-core v0.0.0 (/ws/crates/core)| (*)
    └── lactose-math v0.0.0 (/ws/crates/math)|
        └── libm v0.2.16|arch
";

    fn harness(sim: &str, physics: &str) -> [Root; 2] {
        let tree = |text: &str| boundary_tree(text, &boundary_three).unwrap();
        [
            Root { path: "crates/sim/Cargo.toml".to_owned(), tree: tree(sim), full: false },
            Root {
                path: "crates/physics-api/Cargo.toml".to_owned(),
                tree: tree(physics),
                full: false,
            },
        ]
    }

    #[test]
    fn harness_packages_that_differ_only_by_membership_pass() {
        let roots = harness(SIM, PHYSICS);
        // The trees do differ in membership: each holds a package the other lacks.
        assert!(roots[0].tree.keys().any(|key| key.0.starts_with("xxhash-rust")));
        assert!(roots[1].tree.keys().any(|key| key.0.starts_with("lactose-physics-api")));
        assert!(!roots[1].tree.keys().any(|key| key.0.starts_with("xxhash-rust")));
        assert_eq!(compare("t", &roots), []);
        // As shipped binaries, the same two trees would be findings.
        let full = roots.map(|root| Root { full: true, ..root });
        assert_eq!(compare("t", &full).len(), 2);
    }

    #[test]
    fn a_default_feature_that_adds_nothing_is_folded_before_comparing() {
        let physics = PHYSICS.replace("libm v0.2.16|arch", "libm v0.2.16|arch,default");
        let [sim, harnessed] = harness(SIM, &physics);
        assert_eq!(compare("t", &[sim, harnessed]).len(), 1, "unfolded, the lists differ");
        let defaults = BTreeMap::from([("libm v0.2.16".to_owned(), vec!["arch".to_owned()])]);
        let fold = |root: Root| Root { tree: fold_defaults(root.tree, &defaults), ..root };
        assert_eq!(compare("t", &harness(SIM, &physics).map(fold)), []);
        // `default` turning on a feature the list lacks, or a dependency, is kept.
        for turned_on in [vec!["arch".to_owned(), "unstable".to_owned()], vec!["dep:x".to_owned()]]
        {
            let defaults = BTreeMap::from([("libm v0.2.16".to_owned(), turned_on)]);
            let fold = |root: Root| Root { tree: fold_defaults(root.tree, &defaults), ..root };
            assert_eq!(compare("t", &harness(SIM, &physics).map(fold)).len(), 1);
        }
    }

    #[test]
    fn a_boundary_package_that_tests_its_default_feature_is_reported() {
        for (text, reads) in [
            ("#[cfg(feature = \"default\")]\nfn f() {}", true),
            ("#[cfg(all(feature=\"default\", unix))]", true),
            ("#[cfg(feature =\n    \"default\")]", true),
            ("let on = std::env::var_os(\"CARGO_FEATURE_DEFAULT\");", true),
            ("let all = std::env::var(\"CARGO_CFG_FEATURE\");", true),
            ("#[cfg(feature = \"std\")]\n// the default build", false),
        ] {
            assert_eq!(reads_default(text), reads, "{text}");
        }
        let root =
            std::env::temp_dir().join(format!("lactose-xtask-defaults-{}", std::process::id()));
        let write = |relative: &str, text: &str| {
            let path = root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("reads/src/lib.rs", "pub fn f() {}");
        write("reads/build.rs", "fn main() { let _ = option_env!(\"CARGO_FEATURE_DEFAULT\"); }");
        write("reads/target/debug/out.rs", "#[cfg(feature = \"default\")]");
        write("reads/src/target/mod.rs", "#[cfg(feature = \"default\")] pub fn g() {}");
        write("clean/src/lib.rs", "#[cfg(feature = \"std\")] pub fn f() {}");
        let dir = |name: &str| root.join(name).to_string_lossy().into_owned();
        let dirs = BTreeMap::from([
            ("reads v1.0.0".to_owned(), dir("reads")),
            ("clean v1.0.0".to_owned(), dir("clean")),
        ]);
        let packages: BTreeSet<String> =
            ["reads v1.0.0", "clean v1.0.0", "elsewhere v1.0.0"].map(str::to_owned).into();
        let findings = default_readers(&root, &packages, &dirs);
        std::fs::remove_dir_all(&root).unwrap();
        let findings = findings.unwrap();
        // The build script and the nested `target` module, in path order: output under the
        // package's top-level `target` is not a source, a `target` directory below it is.
        let paths: Vec<&str> = findings.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["reads/build.rs", "reads/src/target/mod.rs"], "{findings:?}");
        assert!(findings.iter().all(|f| f.message.contains("`reads v1.0.0`")));
    }

    #[test]
    fn a_further_host_version_is_compared_only_where_both_trees_hold_one() {
        let derive = "│   └── bytemuck v1.25.2|bytemuck_derive,derive\n";
        let with_syn = |syn: &str| {
            PHYSICS.replacen(
                derive,
                &format!("{derive}│       └── bytemuck_derive v1.12.1 (proc-macro)|\n{syn}"),
                1,
            )
        };
        let three = "│           └── syn v3.0.6|full\n";
        let both = "│           ├── syn v2.0.119|full\n│           └── syn v3.0.6|full\n";
        let sim = with_syn(three);
        let roots = |physics: &str| harness(&sim, physics);
        assert_eq!(compare("t", &roots(&with_syn(both))), [], "syn 3 is shared and equal");
        let other = both.replace("v3.0.6|full", "v3.0.6|full,visit");
        assert_eq!(compare("t", &roots(&with_syn(&other))).len(), 1, "syn 3 differs");
        let disjoint = "│           └── syn v2.0.119|full\n";
        assert_eq!(compare("t", &roots(&with_syn(disjoint))).len(), 1, "no common version");
        // A target package is compared at every version.
        let split = PHYSICS.replace(
            "        └── libm v0.2.16|arch\n",
            "        ├── libm v0.2.16|arch\n        └── libm v0.2.17|arch\n",
        );
        assert_eq!(compare("t", &harness(SIM, &split)).len(), 1);
    }

    #[test]
    fn a_shared_package_compiled_differently_by_two_harness_packages_is_reported() {
        let physics = PHYSICS.replace("libm v0.2.16|arch", "libm v0.2.16|arch,unstable");
        let found: Vec<String> =
            compare("t", &harness(SIM, &physics)).iter().map(ToString::to_string).collect();
        assert_eq!(
            found,
            ["crates/physics-api/Cargo.toml: on t, boundary dependency `libm` (target) is \
                 v0.2.16 [arch, unstable] here but v0.2.16 [arch] for crates/sim/Cargo.toml; \
                 every build must compile the boundary identically"]
        );
        // And against a shipped binary as well as another harness package.
        let mut roots: Vec<Root> = harness(SIM, &physics).into_iter().collect();
        let server = boundary_tree(SIM, &boundary_three).unwrap();
        roots.insert(
            0,
            Root { path: "crates/app-server/Cargo.toml".to_owned(), tree: server, full: true },
        );
        let found = compare("t", &roots);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.iter().all(|finding| finding.to_string().contains("[arch, unstable] here")));
    }

    /// Review of the implementation, M4: a shared package at two versions is one package
    /// compiled differently, not two packages each tree lacks.
    #[test]
    fn a_version_split_between_a_harness_package_and_another_root_is_reported() {
        let physics = PHYSICS.replace("libm v0.2.16|arch", "libm v0.2.17|arch");
        let found: Vec<String> =
            compare("t", &harness(SIM, &physics)).iter().map(ToString::to_string).collect();
        assert_eq!(
            found,
            ["crates/physics-api/Cargo.toml: on t, boundary dependency `libm` (target) is \
                 v0.2.17 [arch] here but v0.2.16 [arch] for crates/sim/Cargo.toml; every build \
                 must compile the boundary identically"]
        );
        let server = Root {
            path: "crates/app-server/Cargo.toml".to_owned(),
            tree: boundary_tree(SIM, &boundary_three).unwrap(),
            full: true,
        };
        let [_, harness] = harness(SIM, &physics);
        assert_eq!(compare("t", &[server, harness]).len(), 1);
    }

    #[test]
    fn the_boundary_tree_is_the_boundary_crates_and_their_dependencies() {
        let found = tree(SERVER);
        let packages: Vec<(&str, Built, Vec<&str>)> = found
            .iter()
            .map(|((p, built), f)| (p.as_str(), *built, f.iter().map(String::as_str).collect()))
            .collect();
        assert_eq!(
            packages,
            [
                ("bytemuck v1.25.2", Built::Target, vec!["[bytemuck_derive, derive]"]),
                ("bytemuck_derive v1.12.1", Built::Host, vec!["[]"]),
                ("cfg-if v1.0.4", Built::Host, vec!["[]"]),
                ("lactose-core v0.0.0", Built::Target, vec!["[]"]),
                ("lactose-math v0.0.0", Built::Target, vec!["[]"]),
                ("libm v0.2.16", Built::Target, vec!["[default]"]),
                ("syn v3.0.6", Built::Host, vec!["[default, derive]"]),
            ],
            "the root, `net` and `tracing` are outside the boundary tree"
        );
    }

    #[test]
    fn identical_boundary_trees_pass_whatever_surrounds_them() {
        let client = SERVER.replace("lactose-app-server", "lactose-app-client").replace(
            "    └── tracing v0.1.44|std",
            "    ├── tracing v0.1.44|std,log\n    └── winit v0.30.0|x11",
        );
        let roots = roots(SERVER, &client);
        assert_eq!(compare("t", &roots), []);
        assert_eq!(compare("t", &roots[..1]), []);
        assert_eq!(compare("t", &[]), []);
    }

    #[test]
    fn a_feature_a_version_or_a_package_that_differs_is_reported() {
        // The client unifies an extra bytemuck feature in and resolves another libm.
        let client = SERVER
            .replace(
                "bytemuck v1.25.2|bytemuck_derive,derive",
                "bytemuck v1.25.2|bytemuck_derive,derive,extern_crate_alloc",
            )
            .replace("libm v0.2.16|default", "libm v0.2.15|default");
        let found: Vec<String> = compare("aarch64-apple-darwin", &roots(SERVER, &client))
            .iter()
            .map(ToString::to_string)
            .collect();
        let head = "crates/app-client/Cargo.toml: on aarch64-apple-darwin, boundary dependency";
        let tail =
            "for crates/app-server/Cargo.toml; every build must compile the boundary identically";
        assert_eq!(
            found,
            [
                format!(
                    "{head} `bytemuck v1.25.2` (target) is [bytemuck_derive, derive, extern_crate_alloc] here but [bytemuck_derive, derive] {tail}"
                ),
                format!("{head} `libm v0.2.15` (target) is [default] here but absent {tail}"),
                format!("{head} `libm v0.2.16` (target) is absent here but [default] {tail}"),
            ]
        );
    }

    #[test]
    fn glam_compiled_without_scalar_math_for_the_target_is_reported() {
        // Review round 2: the D119 claim about glam's `min` and `max` holds under
        // `scalar-math`. A list without it is reported, whatever the other roots hold; a
        // host copy, a list with it, and a package that only shares the prefix are not.
        let server = SERVER.replace(
            "│   └── libm v0.2.16|default",
            "│   ├── libm v0.2.16|default\n│   ├── glam v0.30.10|libm,scalar-math,std\n│   ├── glamx v0.1.0|\n│   └── glam v0.29.3|libm,std",
        );
        let server = server.replace(
            "│           └── syn v3.0.6|default,derive",
            "│           ├── syn v3.0.6|default,derive\n│           └── glam v0.30.10|std",
        );
        let [root, _] = roots(&server, SERVER);
        let found: Vec<String> =
            missing_required("t", &root).iter().map(ToString::to_string).collect();
        assert_eq!(
            found,
            [
                "crates/app-server/Cargo.toml: on t, boundary dependency `glam v0.29.3` is compiled with [libm, std], without `scalar-math`; every build of the boundary compiles it with `scalar-math` (D119)"
            ]
        );
        assert_eq!(missing_required("t", &roots(SERVER, SERVER)[0]), []);
    }

    #[test]
    fn glam_compiled_without_libm_for_the_target_is_reported() {
        let server = SERVER.replace(
            "│   └── libm v0.2.16|default",
            "│   ├── libm v0.2.16|default\n│   └── glam v0.30.10|scalar-math,std",
        );
        let [root, _] = roots(&server, SERVER);
        let found: Vec<String> =
            missing_required("t", &root).iter().map(ToString::to_string).collect();
        assert_eq!(
            found,
            [
                "crates/app-server/Cargo.toml: on t, boundary dependency `glam v0.30.10` is compiled with [scalar-math, std], without `libm`; every build of the boundary compiles it with `libm` (D105)"
            ]
        );
    }

    #[test]
    fn host_and_target_feature_lists_are_compared_separately() {
        // Review item 4. `syn` is compiled for the host below a proc macro and for the
        // target by `math`. In the server the host copy has `full`; in the client the two
        // copies have swapped features. As one unordered set per package they are equal.
        let server = "\
root v0.0.0 (/ws)|
├── lactose-core v0.0.0 (/ws/crates/core)|
│   └── helper-derive v1.0.0 (proc-macro)|
│       └── syn v3.0.6|full
└── lactose-math v0.0.0 (/ws/crates/math)|
    └── syn v3.0.6|derive
";
        let client = server
            .replace("syn v3.0.6|full", "syn v3.0.6|X")
            .replace("syn v3.0.6|derive", "syn v3.0.6|full")
            .replace("syn v3.0.6|X", "syn v3.0.6|derive");
        let found = compare("t", &roots(server, &client));
        let messages: Vec<&str> = found.iter().map(|f| f.message.as_str()).collect();
        assert_eq!(messages.len(), 2, "{messages:#?}");
        assert!(messages[0].contains("`syn v3.0.6` (target) is [full] here but [derive]"));
        assert!(messages[1].contains("`syn v3.0.6` (host) is [derive] here but [full]"));
    }

    #[test]
    fn a_build_dependency_and_everything_below_it_is_host_code() {
        let text = "\
root v0.0.0 (/ws)|
└── lactose-core v0.0.0 (/ws/crates/core)|
    ├── a v1.0.0|
    [build-dependencies]
    └── cc v1.0.0|
        └── shlex v1.0.0|
    [dev-dependencies]
    └── proptest v1.0.0|std
";
        let found = tree(text);
        let built: Vec<(&str, Built)> = found.keys().map(|(p, b)| (p.as_str(), *b)).collect();
        assert_eq!(
            built,
            [
                ("a v1.0.0", Built::Target),
                ("cc v1.0.0", Built::Host),
                ("lactose-core v0.0.0", Built::Target),
                // Review item 3: a harness package's dev-dependencies are in its tree.
                ("proptest v1.0.0", Built::Target),
                ("shlex v1.0.0", Built::Host),
            ]
        );
    }

    #[test]
    fn a_line_in_another_format_is_an_error() {
        assert!(boundary_tree("lactose-core\n", &boundary).is_err());
        assert!(boundary_tree("lactose-core 1.0|\n", &boundary).is_err());
        assert!(boundary_tree("[build-dependencies]\n", &boundary).is_err());
        assert!(boundary_tree("root v1.0.0|\n[features]\n", &boundary).is_err());
    }

    #[test]
    fn a_shipped_binary_missing_from_the_roots_is_reported() {
        // Review item 5.
        let ws = workspace(vec![
            package("lactose-app", &[]),
            package("lactose-app-server", &[]),
            package("lactose-app-client", &[]),
        ]);
        let found = unlisted_binaries(&ws, &["lactose-app-server".to_owned()]);
        assert_eq!(found.len(), 1);
        assert!(found[0].to_string().starts_with(
            "crates/app-client/Cargo.toml: `lactose-app-client` is a shipped binary but is not in [feature_roots]"
        ));
    }

    #[test]
    fn only_the_executor_names_loom() {
        // Row 82 of docs/verification.md, formerly a grep step of the CI workflow.
        use crate::workspace::DepKind::{Dev, Normal};
        let feature = |values: &[&str]| values.iter().map(|v| (*v).to_owned()).collect::<Vec<_>>();
        let mut task = package("lactose-task", &[("loom", Normal)]);
        task.deps[0].optional = true;
        task.features.insert("loom".to_owned(), feature(&["dep:loom"]));
        let mut host = package("lactose-input-host", &[("lactose-task", Normal), ("loom", Dev)]);
        host.deps[1].optional = true;
        host.features.insert("loom".to_owned(), feature(&["dep:loom"]));
        let ws = workspace(vec![task.clone(), host.clone()]);
        assert_eq!(loom_users(&ws), []);

        let tail = "only lactose-task names loom, since a feature turned on in one build turns \
                    its executor into loom's model everywhere (except the optional dependency \
                    and `loom = [\"dep:loom\"]` of a package that builds its own loom models: \
                    lactose-input-host, lactose-net-host, lactose-renderer)";
        let mut ecs = package("lactose-ecs", &[("lactose-task", Normal), ("loom", Dev)]);
        ecs.deps[0].features.push("loom".to_owned());
        ecs.deps[1].rename = Some("model_checker".to_owned());
        ecs.features.insert("loom".to_owned(), feature(&[]));
        ecs.features.insert("check".to_owned(), feature(&["lactose-task?/loom", "loom/futures"]));
        let found: Vec<String> = loom_users(&workspace(vec![task.clone(), ecs]))
            .iter()
            .map(ToString::to_string)
            .collect();
        let at = |what: &str| format!("crates/ecs/Cargo.toml: `lactose-ecs` {what}; {tail}");
        assert_eq!(
            found,
            [
                at("turns on the `loom` feature of `lactose-task`"),
                at("depends on loom (as `model_checker`)"),
                at("has the feature `check` turn on `lactose-task?/loom`"),
                at("has the feature `check` turn on `loom/futures`"),
                at("has a feature named `loom` ([])"),
            ]
        );

        // The exception is the optional dependency and the one feature, nothing wider.
        host.deps[1].optional = false;
        host.features.insert("loom".to_owned(), feature(&["dep:loom", "lactose-task/loom"]));
        let found: Vec<String> =
            loom_users(&workspace(vec![task, host])).iter().map(ToString::to_string).collect();
        assert_eq!(found.len(), 4, "{found:#?}");
        assert!(found[0].contains("depends on loom (as `loom`)"), "{found:#?}");
        assert!(found[1].contains("has a feature named `loom`"), "{found:#?}");
        assert!(found[2].contains("turn on `dep:loom`"), "{found:#?}");
        assert!(found[3].contains("turn on `lactose-task/loom`"), "{found:#?}");
    }

    #[test]
    fn each_package_of_the_models_list_and_no_other_builds_loom_models() {
        use crate::workspace::DepKind::Normal;
        // The excepted shape: loom optional under its own name, and `loom = ["dep:loom"]`.
        let models = |name: &str| {
            let mut package = package(name, &[("loom", Normal)]);
            package.deps[0].optional = true;
            package.features.insert("loom".to_owned(), vec!["dep:loom".to_owned()]);
            package
        };
        let input = models("lactose-input-host");
        let net = models("lactose-net-host");
        // Each entry of the list passes, the last as much as the first.
        assert_eq!(loom_users(&workspace(vec![input.clone(), net.clone()])), []);
        assert_eq!(loom_users(&workspace(vec![net.clone()])), []);

        // The same shape in a package off the list fails.
        let found: Vec<String> = loom_users(&workspace(vec![input, models("lactose-net")]))
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(found.len(), 3, "{found:#?}");
        assert!(found[0].starts_with("crates/net/Cargo.toml: `lactose-net` depends on loom"));
        assert!(found[1].contains("`lactose-net` has a feature named `loom`"), "{found:#?}");
        assert!(found[2].contains("has the feature `loom` turn on `dep:loom`"), "{found:#?}");

        // In net-host, loom as a dependency that is not optional fails.
        let mut required = net;
        required.deps[0].optional = false;
        let found: Vec<String> =
            loom_users(&workspace(vec![required])).iter().map(ToString::to_string).collect();
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(
            found[0].starts_with(
                "crates/net-host/Cargo.toml: `lactose-net-host` depends on loom (as `loom`)"
            ),
            "{found:#?}"
        );

        // Inside the list the exception is loom under its own name and the one feature: loom
        // renamed, or a second feature turning it on, still fails.
        let mut renamed = models("lactose-net-host");
        renamed.deps[0].rename = Some("model_checker".to_owned());
        renamed.features.insert("loom".to_owned(), vec!["dep:model_checker".to_owned()]);
        let found: Vec<String> =
            loom_users(&workspace(vec![renamed])).iter().map(ToString::to_string).collect();
        assert_eq!(found.len(), 2, "{found:#?}");
        assert!(found[0].contains("depends on loom (as `model_checker`)"), "{found:#?}");
        let mut second = models("lactose-net-host");
        second.features.insert("check".to_owned(), vec!["dep:loom".to_owned()]);
        let found: Vec<String> =
            loom_users(&workspace(vec![second])).iter().map(ToString::to_string).collect();
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].contains("has the feature `check` turn on `dep:loom`"), "{found:#?}");
    }

    #[test]
    fn a_feature_value_names_loom_as_the_dependency_or_as_a_feature() {
        for value in ["loom", "dep:loom", "loom/x", "loom?/x", "x/loom", "x?/loom"] {
            assert!(names_loom(value), "{value}");
        }
        for value in ["bloom", "dep:loomish", "x/loomy", "x", "std"] {
            assert!(!names_loom(value), "{value}");
        }
    }
}
