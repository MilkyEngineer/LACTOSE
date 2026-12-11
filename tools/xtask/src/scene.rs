//! `cargo xtask scene <name> <dir>`: writes the sources of a test scene under a directory by
//! running `lactose-scene-gen`'s binary, `scene-gen`, through `cargo run` (D178), as `gpu`
//! runs `ricotta`. The driver links none of the generator, which reaches the cook and the
//! renderer, so building it stays the first step of every CI job.
//!
//! Not a check.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

/// The command that writes the scene `scene` under `dir`, run by `cargo` from `root`, its
/// output on standard error.
fn command(cargo: &str, root: &Path, scene: &str, dir: &Path) -> Command {
    let mut command = Command::new(cargo);
    command
        .args(["run", "--locked", "--quiet", "--package", "lactose-scene-gen", "--bin"])
        .args(["scene-gen", "--", scene])
        .arg(dir)
        .current_dir(root)
        .stdout(Stdio::from(io::stderr()));
    command
}

/// Writes the sources of the scene `scene` under `dir`, an absolute path, by running
/// `scene-gen` with `cargo` from `root`. Its list of what it wrote goes to standard error.
///
/// # Errors
/// If the generator cannot be run, or ends with a failure: an unknown scene, or a file it
/// cannot write.
pub fn write(cargo: &str, root: &Path, scene: &str, dir: &Path) -> Result<(), String> {
    let status = command(cargo, root, scene, dir)
        .status()
        .map_err(|e| format!("cannot run scene-gen: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("scene-gen ended with {status}")) }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn the_generator_runs_by_cargo_from_the_root_with_the_scene_and_the_directory() {
        let dir = Path::new("/out/scene");
        let command = command("cargo", Path::new("/repo"), "field-5k", dir);
        let expected = [
            "run",
            "--locked",
            "--quiet",
            "--package",
            "lactose-scene-gen",
            "--bin",
            "scene-gen",
            "--",
            "field-5k",
            "/out/scene",
        ];
        assert_eq!(command.get_args().collect::<Vec<_>>(), expected.map(OsStr::new));
        assert_eq!(command.get_current_dir(), Some(Path::new("/repo")));
    }
}
