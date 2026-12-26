//! Embeds the boundary build ID (architecture section 9.1; D201): the hash of every file
//! that decides how a world steps, found from the workspace's manifests alone. The rules are
//! `boundary_build_id`'s (`src/journal.rs`) and `README.md`'s, "The session", *The boundary
//! build ID*.
//!
//! `tests/build_id.rs` compiles this file as a module and runs it over trees of its own, so
//! everything here is a function of the directory it is given. Paths are relative to the
//! workspace root, in what is hashed, in what Cargo is told and in every error: a build's
//! output and its messages name no directory of the machine it ran on.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use toml::{Table, Value};
use xxhash_rust::xxh64::Xxh64;

/// The workspace root from this package's, which is where Cargo runs the script.
const ROOT: &str = "../..";

/// The variable `src/journal.rs` reads the ID from, sixteen hexadecimal digits.
const VARIABLE: &str = "LACTOSE_BOUNDARY_BUILD_ID";

/// The inputs that belong to no member and are single files.
const FILES: [&str; 5] =
    ["Cargo.lock", MANIFEST, TIERS, "rust-toolchain.toml", ".cargo/config.toml"];

const MANIFEST: &str = "Cargo.toml";
const TIERS: &str = "crate-tiers.toml";
const VENDOR: &str = "vendor";

/// The member that is a root beside those `[boundary]` lists: it orders a world's setup.
const ASSEMBLY: &str = "lactose-app";

/// The tables of a manifest whose crates are compiled into the member or run to build it.
const TABLES: [&str; 2] = ["dependencies", "build-dependencies"];

fn main() -> Result<(), String> {
    let inputs = Inputs::of(Path::new(ROOT))?;
    for path in &inputs.watched {
        println!("cargo::rerun-if-changed={ROOT}/{path}");
    }
    println!("cargo::rustc-env={VARIABLE}={:016x}", inputs.id(Path::new(ROOT))?);
    Ok(())
}

/// What the ID is made of, by paths relative to the workspace root with `/` between their
/// parts.
#[derive(PartialEq, Eq, Debug)]
pub struct Inputs {
    /// The members whose sources are inputs, by package name.
    pub members: BTreeSet<String>,
    /// Every file that is hashed. Their order is the order they are hashed in: a `String`
    /// orders by its bytes.
    pub files: BTreeSet<String>,
    /// What Cargo watches: each directory of inputs whole, so that a file added under one
    /// reruns the script, each single input file, and every manifest the members were found
    /// from. Each exists: Cargo reruns a script on every build over a path that does not.
    pub watched: BTreeSet<String>,
}

/// A member of the workspace.
struct Member {
    /// Its directory.
    directory: String,
    manifest: Table,
}

impl Inputs {
    /// The inputs of the workspace at `root`, read from its manifests and its directories.
    pub fn of(root: &Path) -> Result<Self, String> {
        let workspace = table(root, MANIFEST)?;
        let all = members(root, &workspace)?;
        let mut files: BTreeSet<String> = FILES.map(str::to_owned).into();
        let mut watched = files.clone();
        watched.extend(all.values().map(|member| join(&member.directory, MANIFEST)));

        let members = boundary(root, &workspace, &all)?;
        for name in &members {
            let Member { directory, manifest } = &all[name];
            files.insert(join(directory, MANIFEST));
            if let Some(script) = build_script(manifest) {
                let path = join(directory, script);
                if !plain(script) {
                    return Err(format!("{path}: a build script lies outside its member"));
                }
                watched.insert(path.clone());
                files.insert(path);
            }
            let source = join(directory, "src");
            walk(root, &source, &mut files)?;
            watched.insert(source);
        }
        walk(root, VENDOR, &mut files)?;
        watched.insert(VENDOR.to_owned());
        Ok(Self { members, files, watched })
    }

    /// The boundary build ID: the xxh64, seed zero, of each file's path and content in
    /// order, each behind its length, a path's as a `u32` and a content's as a `u64`,
    /// little-endian.
    pub fn id(&self, root: &Path) -> Result<u64, String> {
        let mut hasher = Xxh64::new(0);
        for path in &self.files {
            let bytes = fs::read(root.join(path)).map_err(|error| at(path, &error))?;
            let length = u32::try_from(path.len()).map_err(|error| at(path, &error))?;
            hasher.update(&length.to_le_bytes());
            hasher.update(path.as_bytes());
            hasher.update(&(bytes.len() as u64).to_le_bytes());
            hasher.update(&bytes);
        }
        Ok(hasher.digest())
    }
}

/// Every member of the workspace by package name, from its `members` patterns: a directory,
/// or every directory in one that holds a manifest.
fn members(root: &Path, workspace: &Table) -> Result<BTreeMap<String, Member>, String> {
    let patterns = strings(MANIFEST, workspace, &["workspace", "members"])?;
    let mut directories = BTreeSet::new();
    for pattern in patterns {
        let parent = pattern.strip_suffix("/*");
        if parent.unwrap_or(pattern).contains(['*', '?', '[']) {
            return Err(format!("{MANIFEST}: the members pattern `{pattern}` is not read"));
        }
        let Some(parent) = parent else {
            directories.insert(pattern.to_owned());
            continue;
        };
        for (name, _) in entries(root, parent)? {
            let directory = join(parent, &name);
            if root.join(&directory).join(MANIFEST).is_file() {
                directories.insert(directory);
            }
        }
    }
    let mut members = BTreeMap::new();
    for directory in directories {
        let path = join(&directory, MANIFEST);
        let manifest = table(root, &path)?;
        let name = manifest.get("package").and_then(|package| package.get("name"));
        let name = name.and_then(Value::as_str).ok_or_else(|| at(&path, &"names no package"))?;
        members.insert(name.to_owned(), Member { directory, manifest });
    }
    Ok(members)
}

/// The boundary members: the crates of `[boundary]` that exist and [`ASSEMBLY`], with every
/// member one of them is built from, at any depth.
fn boundary(
    root: &Path,
    workspace: &Table,
    all: &BTreeMap<String, Member>,
) -> Result<BTreeSet<String>, String> {
    let tiers = table(root, TIERS)?;
    let mut open = strings(TIERS, &tiers, &["boundary", "crates"])?;
    open.push(ASSEMBLY);
    let shared = workspace.get("workspace").and_then(|table| table.get("dependencies"));
    let shared = shared.and_then(Value::as_table);
    let mut found = BTreeSet::new();
    while let Some(name) = open.pop() {
        // A registry crate, which its checksum in the lock file covers, or a listed crate
        // that is not written yet.
        let Some(member) = all.get(name) else { continue };
        if found.insert(name.to_owned()) {
            open.extend(dependencies(&member.manifest).map(|(key, entry)| {
                let inherited = entry.get("workspace").and_then(Value::as_bool) == Some(true);
                let entry =
                    if inherited { shared.and_then(|table| table.get(key)) } else { Some(entry) };
                // The package behind a dependency renamed.
                let package = entry.and_then(|entry| entry.get("package"));
                package.and_then(Value::as_str).unwrap_or(key)
            }));
        }
    }
    Ok(found)
}

/// Every entry of `manifest`'s normal and build dependency tables, a target's included. An
/// optional one is an entry like another: which features a binary chose is not read here.
fn dependencies(manifest: &Table) -> impl Iterator<Item = (&str, &Value)> {
    let targets = manifest.get("target").and_then(Value::as_table);
    let targets = targets.into_iter().flat_map(Table::values).filter_map(Value::as_table);
    core::iter::once(manifest)
        .chain(targets)
        .flat_map(|table| TABLES.into_iter().filter_map(|name| table.get(name)?.as_table()))
        .flat_map(|table| table.iter().map(|(key, entry)| (key.as_str(), entry)))
}

/// The build script `manifest` names. Cargo's default is not looked for: `cargo xtask
/// boundary` refuses a member that has one and does not name it.
fn build_script(manifest: &Table) -> Option<&str> {
    manifest.get("package")?.get("build")?.as_str()
}

/// Adds every file under `directory` to `files`, those below a name that begins with a dot
/// left out.
fn walk(root: &Path, directory: &str, files: &mut BTreeSet<String>) -> Result<(), String> {
    for (name, kind) in entries(root, directory)? {
        if name.starts_with('.') {
            continue;
        }
        let path = join(directory, &name);
        if kind.is_dir() {
            walk(root, &path, files)?;
        } else if kind.is_file() {
            files.insert(path);
        } else {
            // What a link names may lie outside the tree, where nothing watches it.
            return Err(at(&path, &"is neither a file nor a directory"));
        }
    }
    Ok(())
}

/// The names in `directory` and what each is, in no order.
fn entries(root: &Path, directory: &str) -> Result<Vec<(String, fs::FileType)>, String> {
    let read = fs::read_dir(root.join(directory)).map_err(|error| at(directory, &error))?;
    read.map(|entry| {
        let entry = entry.map_err(|error| at(directory, &error))?;
        let kind = entry.file_type().map_err(|error| at(directory, &error))?;
        let name = entry.file_name().into_string();
        let name = name.map_err(|_| at(directory, &"holds a name that is not UTF-8"))?;
        Ok((name, kind))
    })
    .collect()
}

/// The TOML file at `path`.
fn table(root: &Path, path: &str) -> Result<Table, String> {
    let text = fs::read_to_string(root.join(path)).map_err(|error| at(path, &error))?;
    text.parse().map_err(|error: toml::de::Error| at(path, &error.message()))
}

/// The array of strings of `table`, the file at `path`, under `keys`.
fn strings<'a>(path: &str, table: &'a Table, keys: &[&str; 2]) -> Result<Vec<&'a str>, String> {
    let array = table.get(keys[0]).and_then(|section| section.get(keys[1]));
    let array = array.and_then(Value::as_array);
    array
        .and_then(|array| array.iter().map(Value::as_str).collect())
        .ok_or_else(|| format!("{path}: `[{}] {}` is no list of names", keys[0], keys[1]))
}

/// Whether `path` stays under the directory it is relative to, and is written one way.
fn plain(path: &str) -> bool {
    !path.contains(['\\', ':']) && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn join(directory: &str, name: &str) -> String {
    format!("{directory}/{name}")
}

fn at(path: &str, error: &dyn core::fmt::Display) -> String {
    format!("{path}: {error}")
}
