//! `scene-gen SCENE DIR` writes the sources of the scene `SCENE` under the directory `DIR`,
//! creating each file's directory, and prints each path written below `DIR`, in byte order
//! (`README.md`, "The command line"). Exits 1 with the error on stderr when a source cannot be
//! made or written, 2 with the usage when the arguments are wrong. `cargo xtask scene` runs it.

#![forbid(unsafe_code)]

use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: scene-gen SCENE DIR";

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let [scene, dir] = arguments.as_slice() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let Some(scene) = scene.to_str() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match write(scene, Path::new(dir)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("scene-gen: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Writes each source of `scene` under `dir`.
fn write(scene: &str, dir: &Path) -> Result<(), String> {
    let sources = lactose_scene_gen::sources(scene).map_err(|error| error.to_string())?;
    for source in sources {
        let file = source.path.split('/').fold(dir.to_path_buf(), |path, name| path.join(name));
        let parent = file.parent().expect("a file below the directory");
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
        std::fs::write(&file, &source.bytes)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        println!("{}", source.path);
    }
    Ok(())
}
