//! `cargo xtask scene <name> <dir>`: writes the sources of a test scene under a directory by
//! running `lactose-scene-gen`'s binary, `scene-gen`, through `cargo run` (D178), as `gpu`
//! runs `ricotta`. The driver links none of the generator, which reaches the cook and the
//! renderer, so building it stays the first step of every CI job. [`cook`] makes a pack of the
//! sources, and [`pack`] writes the pack of the scene's assets no source holds, for the
//! client's runs over them (`gpu --client`).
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

/// The command that writes the assets of the scene `scene` that no source holds as the pack
/// `pack`, run by `cargo` from `root`, its output on standard error.
fn pack_command(cargo: &str, root: &Path, scene: &str, pack: &Path) -> Command {
    let mut command = Command::new(cargo);
    command
        .args(["run", "--locked", "--quiet", "--package", "lactose-scene-gen", "--bin"])
        .args(["scene-gen", "--", "--pack", scene])
        .arg(pack)
        .current_dir(root)
        .stdout(Stdio::from(io::stderr()));
    command
}

/// Writes the assets of the scene `scene` that no source holds as the pack `pack`, an absolute
/// path, by running `scene-gen --pack` with `cargo` from `root`.
///
/// # Errors
/// If the generator cannot be run, or ends with a failure: a scene with no such asset, or a
/// file it cannot write.
pub fn pack(cargo: &str, root: &Path, scene: &str, pack: &Path) -> Result<(), String> {
    let status = pack_command(cargo, root, scene, pack)
        .status()
        .map_err(|e| format!("cannot run scene-gen: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("scene-gen --pack ended with {status}")) }
}

/// The command that cooks the sources under `sources` into the pack `pack`, run by `cargo`
/// from `root`, its output on standard error. A scene has no shader, so it names no `slangc`.
fn cook_command(cargo: &str, root: &Path, sources: &Path, pack: &Path) -> Command {
    let mut command = Command::new(cargo);
    command
        .args(["run", "--locked", "--quiet", "--package", "lactose-cook", "--bin", "ricotta", "--"])
        .args([sources, pack])
        .current_dir(root)
        .stdout(Stdio::from(io::stderr()));
    command
}

/// Cooks the scene sources under `sources` into the pack `pack`, both absolute paths, by
/// running `ricotta` with `cargo` from `root`.
///
/// # Errors
/// If the cook cannot be run, or ends with a failure.
pub fn cook(cargo: &str, root: &Path, sources: &Path, pack: &Path) -> Result<(), String> {
    let status = cook_command(cargo, root, sources, pack)
        .status()
        .map_err(|e| format!("cannot run ricotta: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("ricotta ended with {status}")) }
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

    #[test]
    fn the_generator_writes_a_pack_by_cargo_from_the_root() {
        let command = pack_command("cargo", Path::new("/repo"), "walkers", Path::new("/o/s.pack"));
        let expected = [
            "run",
            "--locked",
            "--quiet",
            "--package",
            "lactose-scene-gen",
            "--bin",
            "scene-gen",
            "--",
            "--pack",
            "walkers",
            "/o/s.pack",
        ];
        assert_eq!(command.get_args().collect::<Vec<_>>(), expected.map(OsStr::new));
        assert_eq!(command.get_current_dir(), Some(Path::new("/repo")));
    }

    #[test]
    fn the_cook_runs_by_cargo_from_the_root_with_no_slangc() {
        let (sources, pack) = (Path::new("/out/sources"), Path::new("/out/packs/s.pack"));
        let command = cook_command("cargo", Path::new("/repo"), sources, pack);
        let expected = [
            "run",
            "--locked",
            "--quiet",
            "--package",
            "lactose-cook",
            "--bin",
            "ricotta",
            "--",
            "/out/sources",
            "/out/packs/s.pack",
        ];
        assert_eq!(command.get_args().collect::<Vec<_>>(), expected.map(OsStr::new));
        assert_eq!(command.get_current_dir(), Some(Path::new("/repo")));
    }
}
