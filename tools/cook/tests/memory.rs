//! Sources held in memory (`README.md`, "Sources held in memory"): the entry cooks the files
//! a directory holds to the names, IDs and versions `cook` publishes for that directory, and
//! refuses a path no directory could hold, a shader source and a tree with no source.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use crate::common;
use crate::texture::textured;

use common::{Env, knight, knight_bin};
use lactose_cook::{cook, cook_in_memory};
use lactose_core::ErrorKind;

/// The knight, a skeleton and a mesh from one source, and a mesh whose materials use five
/// textures, one of them twice: every kind the entry cooks.
fn files() -> BTreeMap<String, Vec<u8>> {
    let mut files: BTreeMap<String, Vec<u8>> = textured().into_iter().collect();
    files.insert("characters/knight.gltf".to_owned(), knight());
    files.insert("characters/knight.bin".to_owned(), knight_bin());
    files
}

#[test]
fn the_entry_cooks_what_the_directory_cook_publishes() {
    let env = Env::new("memory-alike");
    let files = files();
    let sources = env.dir.join("sources");
    env.write_owned(&sources, &files.clone().into_iter().collect::<Vec<_>>());
    let published = env.wait(cook(&env.io, &sources, &env.dir.join("out.pack"), None)).unwrap();
    let held = cook_in_memory(&files).unwrap();
    let names: Vec<_> = held.iter().map(|(published, _)| published.name.as_str()).collect();
    assert!(names.contains(&"characters/knight.skeleton"), "{names:?}");
    assert!(names.contains(&"rgba8.srgb.texture"), "{names:?}");
    assert_eq!(held.iter().map(|(published, _)| published.clone()).collect::<Vec<_>>(), published);
    for (published, cooked) in &held {
        assert_eq!(cooked.version(), published.version, "{}", published.name);
    }
}

#[test]
fn the_entry_refuses_a_path_no_directory_holds() {
    let source = knight();
    for paths in [
        &["characters/../knight.gltf"][..],
        &["./knight.gltf"],
        &["characters//knight.gltf"],
        &["/knight.gltf"],
        &["characters\\knight.gltf"],
        &["knight.gltf/"],
        &["knight", "knight/knight.gltf"],
        // `-` sorts before `/`: a key can stand between a file and the paths below it.
        &["knight", "knight-x", "knight/knight.gltf"],
        &["characters", "characters-x", "characters.gltf", "characters/knight.gltf"],
    ] {
        let files: BTreeMap<_, _> =
            paths.iter().map(|path| ((*path).to_owned(), source.clone())).collect();
        let error = cook_in_memory(&files).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{paths:?}: {error}");
        assert!(error.message().contains("not a file's path"), "{paths:?}: {error}");
    }
}

/// The listing's rules for names are `cook`'s, and a shader source or a tree without a
/// source is refused.
#[test]
fn the_entry_refuses_what_the_listing_refuses_and_a_shader() {
    let refused = [
        ("knight.GLTF", ErrorKind::InvalidData, "rename it `knight.gltf`"),
        (".gltf", ErrorKind::InvalidData, "only an ending"),
        ("knight.glb", ErrorKind::Unsupported, "a binary glTF"),
        ("lit.slang", ErrorKind::Unsupported, "a shader source"),
        ("knight.bin", ErrorKind::NotFound, "no `.gltf` or `.scene` file"),
        ("world.Scene", ErrorKind::InvalidData, "rename it `world.scene`"),
        (".scene", ErrorKind::InvalidData, "only an ending"),
    ];
    for (path, kind, message) in refused {
        let files = BTreeMap::from([(path.to_owned(), knight())]);
        let error = cook_in_memory(&files).unwrap_err();
        assert_eq!(error.kind(), kind, "{path}: {error}");
        assert!(error.message().contains(message), "{path}: {error}");
    }
    let error = cook_in_memory(&BTreeMap::new()).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound, "{error}");
}

/// A buffer the source names in another case is not read, as in a directory.
#[test]
fn the_entry_reads_a_buffer_in_its_exact_case_alone() {
    let mut files = files();
    let bin = files.remove("characters/knight.bin").unwrap();
    files.insert("characters/Knight.bin".to_owned(), bin);
    let error = cook_in_memory(&files).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound, "{error}");
    assert!(error.message().starts_with("characters/knight.gltf: "), "{error}");
}
