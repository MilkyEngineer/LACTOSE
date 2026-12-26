//! The boundary build ID (README, "The session", *The boundary build ID*; D201): the build
//! script, compiled here as a module and run over small workspaces of this file's own, and
//! over the workspace this test was built from.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use lactose_core::xxh64;

#[path = "../build.rs"]
#[allow(dead_code, reason = "`main` is the script's entry point; the tests call what it calls")]
mod script;

use script::Inputs;

/// A workspace in a directory of its own, removed when dropped.
struct Tree(PathBuf);

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The root's manifest: two shared crates, one of them behind another name.
const ROOT: &str = r#"
[workspace]
members = ["crates/*", "tools/one"]
exclude = ["vendor"]

[workspace.dependencies]
core-one = { path = "crates/core" }
renamed = { package = "macros-one", path = "crates/macros" }
serde = "1"
"#;

/// Each file of the small workspace: whether it is an input, its path and its content.
/// `core-one` and `sim-one` are listed in `[boundary]`, `later-one` too and is not written
/// yet; the others are reached, or not, through a manifest.
const FILES: [(bool, &str, &str); 34] = [
    (true, "Cargo.toml", ROOT),
    (true, "Cargo.lock", "version = 4\n"),
    (true, "crate-tiers.toml", "[boundary]\ncrates = [\"core-one\", \"sim-one\", \"later-one\"]\n"),
    (true, "rust-toolchain.toml", "[toolchain]\nchannel = \"1.99\"\n"),
    (true, ".cargo/config.toml", "[build]\n"),
    (true, "vendor/solver/src/lib.rs", "pub fn solve() {}\r\n"),
    (true, "vendor/solver.patch", "+\n"),
    (false, "vendor/solver/.cargo_vcs_info.json", "{}"),
    (true, "crates/core/Cargo.toml", "[package]\nname = \"core-one\"\n"),
    (true, "crates/core/src/lib.rs", "//! Core.\n"),
    (true, "crates/core/src/deep/er/leaf.txt", "leaf"),
    (false, "crates/core/src/.leaf.rs.swp", "x"),
    (false, "crates/core/src/.hidden/leaf.rs", "x"),
    (false, "crates/core/README.md", "core\n"),
    (false, "crates/core/tests/unit.rs", "\n"),
    (
        true,
        "crates/sim/Cargo.toml",
        "[package]\nname = \"sim-one\"\nbuild = \"gen/build.rs\"\n\
         [dependencies]\ncore-one.workspace = true\nserde.workspace = true\n\
         renamed = { workspace = true, optional = true }\n\
         [target.'cfg(windows)'.dependencies]\nwindows-one = { path = \"../windows\" }\n\
         [dev-dependencies]\ntest-one = { path = \"../test\" }\n",
    ),
    (true, "crates/sim/src/lib.rs", "//! Sim.\n"),
    (true, "crates/sim/gen/build.rs", "fn main() {}\n"),
    (false, "crates/sim/gen/notes.txt", "\n"),
    (true, "crates/macros/Cargo.toml", "[package]\nname = \"macros-one\"\n"),
    (true, "crates/macros/src/lib.rs", "//! Macros.\n"),
    (true, "crates/windows/Cargo.toml", "[package]\nname = \"windows-one\"\n"),
    (true, "crates/windows/src/lib.rs", "//! Windows.\n"),
    (false, "crates/test/Cargo.toml", "[package]\nname = \"test-one\"\n"),
    (false, "crates/test/src/lib.rs", "//! Test.\n"),
    (
        true,
        "crates/app/Cargo.toml",
        "[package]\nname = \"lactose-app\"\n\
         [build-dependencies]\nhost-one = { path = \"../host\" }\n",
    ),
    (true, "crates/app/src/lib.rs", "//! App.\n"),
    (true, "crates/host/Cargo.toml", "[package]\nname = \"host-one\"\n"),
    (true, "crates/host/src/lib.rs", "//! Host.\n"),
    (false, "crates/render/Cargo.toml", "[package]\nname = \"render-one\"\n"),
    (false, "crates/render/src/lib.rs", "//! Render.\n"),
    (false, "crates/render/build.rs", "fn main() {}\n"),
    (false, "tools/one/Cargo.toml", "[package]\nname = \"tool-one\"\n"),
    (false, "crates/no-crate.txt", "\n"),
];

/// The small workspace, its files written in the order given and in the opposite one.
fn tree(reversed: bool) -> Tree {
    static CALLS: AtomicU32 = AtomicU32::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let name = format!("{}-{call}", std::process::id());
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build_id").join(name);
    let tree = Tree(root);
    let mut files = FILES.to_vec();
    if reversed {
        files.reverse();
    }
    for (_, path, content) in files {
        tree.write(path, content);
    }
    tree
}

impl Tree {
    fn write(&self, path: &str, content: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().expect("under the root")).unwrap();
        fs::write(path, content).unwrap();
    }

    fn read(&self) -> Result<(Inputs, u64), String> {
        let inputs = Inputs::of(&self.0)?;
        let id = inputs.id(&self.0)?;
        Ok((inputs, id))
    }

    fn id(&self) -> u64 {
        self.read().unwrap().1
    }

    /// The refusal, which names no directory of this machine.
    fn refused(&self) -> String {
        let error = self.read().expect_err("the tree is refused");
        let root = self.0.to_str().expect("a test directory's name is UTF-8");
        assert!(!error.contains(root), "{error}");
        error
    }
}

#[test]
fn the_id_is_the_hash_of_every_input_in_path_order() {
    let tree = tree(false);
    let (inputs, id) = tree.read().unwrap();
    let members = ["core-one", "host-one", "lactose-app", "macros-one", "sim-one", "windows-one"];
    assert!(inputs.members.iter().eq(members), "{:?}", inputs.members);

    let mut files: Vec<(&str, &str)> =
        FILES.iter().filter(|file| file.0).map(|&(_, path, content)| (path, content)).collect();
    files.sort_unstable_by_key(|file| file.0.as_bytes());
    let mut stream = Vec::new();
    for (path, content) in files {
        stream.extend_from_slice(&u32::try_from(path.len()).unwrap().to_le_bytes());
        stream.extend_from_slice(path.as_bytes());
        stream.extend_from_slice(&(content.len() as u64).to_le_bytes());
        stream.extend_from_slice(content.as_bytes());
    }
    assert_eq!(id, xxh64(&stream, 0));
}

#[test]
fn two_checkouts_at_different_paths_have_one_id() {
    let (one, other) = (tree(false), tree(true));
    assert_ne!(one.0, other.0);
    assert_eq!(one.read().unwrap(), other.read().unwrap());
}

/// Every file of the tree edited, one at a time, and put back: an input moves the ID and
/// nothing else does. The bytes are hashed as they stand, so a line ending is an edit.
#[test]
fn an_edit_moves_the_id_where_the_file_is_an_input_and_nowhere_else() {
    let tree = tree(false);
    let before = tree.id();
    for (input, path, content) in FILES {
        for edited in [format!("{content}\n"), content.replace('\n', "\r\n")] {
            if edited == content || edited.contains("\r\r") {
                continue;
            }
            tree.write(path, &edited);
            assert_eq!(tree.id() != before, input, "{path} edited to {edited:?}");
        }
        tree.write(path, content);
        assert_eq!(tree.id(), before, "{path} put back");
    }
}

/// What enters or leaves the inputs, with no other file edited.
#[test]
fn a_file_added_moved_or_removed_under_an_input_root_moves_the_id() {
    let tree = tree(false);
    let mut seen = BTreeSet::from([tree.id()]);
    for path in ["crates/core/src/stray.orig", "vendor/solver/new.rs", "crates/host/src/new/a.rs"] {
        tree.write(path, "");
        assert!(seen.insert(tree.id()), "{path} added");
    }
    let from = tree.0.join("crates/core/src/stray.orig");
    fs::rename(&from, tree.0.join("crates/core/src/stray.new")).unwrap();
    assert!(seen.insert(tree.id()), "a file under another name");
    fs::remove_file(tree.0.join("vendor/solver/new.rs")).unwrap();
    assert!(seen.insert(tree.id()), "a file removed");
}

/// The member set follows the manifests: a feature line, an edge that makes a crate a
/// member, and a listed crate that comes to exist.
#[test]
fn a_manifest_decides_what_the_inputs_are() {
    let tree = tree(false);
    let (inputs, before) = tree.read().unwrap();
    assert!(!inputs.members.contains("render-one"));
    let core = "[package]\nname = \"core-one\"\n";
    tree.write("crates/core/Cargo.toml", &format!("{core}[features]\nfast = []\n"));
    assert_ne!(tree.id(), before, "a feature");

    let edge = "[build-dependencies]\nrender-one = { path = \"../render\" }\n";
    tree.write("crates/core/Cargo.toml", &format!("{core}{edge}"));
    let (inputs, _) = tree.read().unwrap();
    assert!(inputs.members.contains("render-one"));
    assert!(inputs.files.contains("crates/render/src/lib.rs"));
    // Its manifest names no build script, which `cargo xtask boundary` refuses.
    assert!(!inputs.files.contains("crates/render/build.rs"));

    tree.write("crates/later/Cargo.toml", "[package]\nname = \"later-one\"\n");
    tree.write("crates/later/src/lib.rs", "\n");
    assert!(tree.read().unwrap().0.members.contains("later-one"));
}

#[test]
fn what_is_watched_exists_and_holds_every_input() {
    let tree = tree(false);
    let (inputs, _) = tree.read().unwrap();
    for path in &inputs.watched {
        assert!(tree.0.join(path).exists(), "{path} is watched and does not exist");
    }
    for path in &inputs.files {
        let held = |watched: &String| {
            path.strip_prefix(watched.as_str())
                .is_some_and(|rest| matches!(rest.get(..1), None | Some("/")))
        };
        assert!(inputs.watched.iter().any(held), "{path} is an input and not watched");
    }
    // A directory is watched whole, and the manifests the member set was read from are
    // watched, a member's or not.
    for path in ["vendor", "crates/sim/src", "crates/render/Cargo.toml", "tools/one/Cargo.toml"] {
        assert!(inputs.watched.contains(path), "{path} is not watched");
    }
    assert!(!inputs.watched.iter().any(|path| path.starts_with("crates/render/src")));
}

#[test]
fn a_tree_the_script_cannot_read_is_refused() {
    let tree = tree(false);
    fs::remove_file(tree.0.join("Cargo.lock")).unwrap();
    assert!(tree.refused().starts_with("Cargo.lock: "));
    tree.write("Cargo.lock", "");

    let sim = "[package]\nname = \"sim-one\"\nbuild = ";
    for script in ["../core/build.rs", "/build.rs", "C:/build.rs", "gen\\\\build.rs", "./build.rs"]
    {
        tree.write("crates/sim/Cargo.toml", &format!("{sim}\"{script}\"\n"));
        assert!(tree.refused().ends_with("a build script lies outside its member"), "{script}");
    }
    tree.write("crates/sim/Cargo.toml", "[package]\n");
    assert_eq!(tree.refused(), "crates/sim/Cargo.toml: names no package");
    tree.write("crates/sim/Cargo.toml", "[package\n");
    assert!(tree.refused().starts_with("crates/sim/Cargo.toml: "));
    tree.write("crates/sim/Cargo.toml", "[package]\nname = \"sim-one\"\n");

    tree.write("Cargo.toml", "[workspace]\nmembers = [\"crates/s*\"]\n");
    assert_eq!(tree.refused(), "Cargo.toml: the members pattern `crates/s*` is not read");
    tree.write("Cargo.toml", ROOT);
    tree.write("crate-tiers.toml", "[boundary]\ncrates = [1]\n");
    assert_eq!(tree.refused(), "crate-tiers.toml: `[boundary] crates` is no list of names");
    fs::remove_file(tree.0.join("crate-tiers.toml")).unwrap();
    assert!(tree.refused().starts_with("crate-tiers.toml: "));
}

#[cfg(unix)]
#[test]
fn a_link_under_an_input_root_is_refused() {
    let tree = tree(false);
    std::os::unix::fs::symlink("lib.rs", tree.0.join("crates/core/src/link.rs")).unwrap();
    assert_eq!(tree.refused(), "crates/core/src/link.rs: is neither a file nor a directory");
}

/// The value this binary was built with is the tree's it was built from, whose members are
/// the ones the README names, and whose inputs outside `vendor/` are LF on every host.
#[test]
fn the_embedded_id_is_this_workspaces() {
    // A test runs in its package's directory, as the script does.
    let root = Path::new("../..");
    let inputs = Inputs::of(root).unwrap();
    assert_eq!(lactose_app::boundary_build_id().0, inputs.id(root).unwrap());

    let listed = [
        "core",
        "math",
        "ecs",
        "sim",
        "anim",
        "predict",
        "physics-api",
        "physics-rapier",
        "bundle",
        "input",
        "net-api",
        "asset-api",
        "ecs-macros",
        "present-api",
        "reflect",
        "reflect-macros",
        "task",
        "app",
        "asset",
        "io",
        "net",
        "net-host",
        "persist",
        "rhi-api",
    ];
    for name in listed {
        assert!(inputs.members.contains(&format!("lactose-{name}")), "{name}");
    }
    assert!(inputs.members.contains("game-sim"));
    for name in ["renderer", "platform", "app-client", "app-headless", "xtask"] {
        assert!(!inputs.members.contains(&format!("lactose-{name}")), "{name}");
    }
    assert!(inputs.files.contains("crates/app/build.rs"));
    assert!(inputs.files.contains("crates/task/build.rs"));
    for path in inputs.files.iter().filter(|path| !path.starts_with("vendor/")) {
        let bytes = fs::read(root.join(path)).unwrap();
        assert!(!bytes.windows(2).any(|pair| pair == b"\r\n"), "{path} holds a CRLF");
    }
}
