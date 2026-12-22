//! `scene-gen SCENE DIR` writes the sources of the scene `SCENE` under the directory `DIR`,
//! creating each file's directory, and prints each path written below `DIR`, in byte order
//! (`README.md`, "The command line"). Exits 1 with the error on stderr when a source cannot be
//! made or written, 2 with the usage when the arguments are wrong. `cargo xtask scene` runs it.
//!
//! `scene-gen --pack SCENE PACK` writes the assets of `SCENE` that no source holds as one pack
//! at `PACK`, and exits 1 for a scene with none.

#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::fs::File;
use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: scene-gen SCENE DIR\n       scene-gen --pack SCENE PACK";

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let Some(wrote) = run(&arguments) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match wrote {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("scene-gen: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Runs the form `arguments` give; `None` where they give neither.
fn run(arguments: &[OsString]) -> Option<Result<(), String>> {
    match arguments {
        [flag, scene, pack] if flag == "--pack" => {
            Some(write_pack(scene.to_str()?, Path::new(pack)))
        }
        [flag, _] if flag == "--pack" => None,
        [scene, dir] => Some(write(scene.to_str()?, Path::new(dir))),
        _ => None,
    }
}

/// Writes the assets of `scene` that no source holds as one pack at `pack`, creating its
/// directory: whole beside it and then renamed over it, so that no reader of `pack` sees a
/// part of one.
fn write_pack(scene: &str, pack: &Path) -> Result<(), String> {
    let bytes = lactose_scene_gen::pack(scene).map_err(|error| error.to_string())?;
    let at = |path: &Path| {
        let path = path.display().to_string();
        move |error: std::io::Error| format!("{path}: {error}")
    };
    let name = pack.file_name().ok_or_else(|| format!("{}: no file name", pack.display()))?;
    if let Some(parent) = pack.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(at(parent))?;
    }
    let mut part = name.to_os_string();
    part.push(format!(".{}.part", std::process::id()));
    let part = pack.with_file_name(part);
    let written = File::create(&part)
        .and_then(|mut file| {
            file.write_all(&bytes)?;
            file.sync_all()
        })
        .map_err(at(&part))
        .and_then(|()| std::fs::rename(&part, pack).map_err(at(pack)));
    if written.is_err() {
        // The first failure is what is reported; there may be no part to remove.
        let _ = std::fs::remove_file(&part);
    }
    written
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
