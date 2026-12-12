//! Each source's bytes, files and values, hash to the digest checked in, on every host that
//! runs the CI `check` job (`README.md`, "Digests"); and the command writes the sources.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;

use lactose_scene_gen::{SCENES, digests, sources};

/// The checked-in digests: `README.md`, "Digests".
const CHECKED_IN: &str = include_str!("../digests.txt");

/// The digests file as this host computes it.
fn computed() -> String {
    let mut text = String::from(
        "# The digest of each source of each scene, files and values (README.md, \"Digests\").\n\
         # Written by the test `digests::each_source_hashes_to_its_checked_in_digest`, which\n\
         # prints this file whole where a digest differs.\n",
    );
    for scene in SCENES {
        for (name, digest) in digests(scene).unwrap() {
            writeln!(text, "{scene} {name} {digest:#018x}").unwrap();
        }
    }
    text
}

#[test]
fn each_source_hashes_to_its_checked_in_digest() {
    let computed = computed();
    let differ: Vec<&str> = computed
        .lines()
        .filter(|line| !CHECKED_IN.lines().any(|checked| checked == *line))
        .collect();
    let gone: Vec<&str> =
        CHECKED_IN.lines().filter(|line| !computed.lines().any(|now| now == *line)).collect();
    assert!(
        differ.is_empty() && gone.is_empty() && computed == CHECKED_IN,
        "the sources differ from their checked-in digests.\nComputed and not checked in: \
         {differ:#?}\nChecked in and not computed: {gone:#?}\nThe file as this host computes \
         it:\n{computed}"
    );
}

/// The command writes each source of a scene, and nothing else, byte for byte.
#[test]
fn the_command_writes_each_source() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("scene-gen").join("command");
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("{} not removed: {error}", dir.display()),
    }
    let run = Command::new(env!("CARGO_BIN_EXE_scene-gen")).arg("field-5k").arg(&dir).output();
    let run = run.expect("the command runs");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let expected = sources("field-5k").unwrap();
    let printed: Vec<String> =
        String::from_utf8(run.stdout).unwrap().lines().map(str::to_owned).collect();
    let paths: Vec<String> = expected.iter().map(|source| source.path.clone()).collect();
    assert_eq!(printed, paths);
    for source in &expected {
        let written = std::fs::read(dir.join(&source.path)).unwrap();
        assert!(written == source.bytes, "{}", source.path);
    }
    let field = std::fs::read_dir(dir.join("field")).unwrap().count();
    assert_eq!(field, expected.len() - 1, "the mesh sources");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "the scene source and `field`");

    let unknown = Command::new(env!("CARGO_BIN_EXE_scene-gen")).arg("nowhere").arg(&dir).output();
    let unknown = unknown.expect("the command runs");
    assert_eq!(unknown.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("no scene `nowhere`"));
    let usage = Command::new(env!("CARGO_BIN_EXE_scene-gen")).arg("field-5k").output();
    assert_eq!(usage.expect("the command runs").status.code(), Some(2));
}
