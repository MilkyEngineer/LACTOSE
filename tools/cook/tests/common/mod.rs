//! What the cooker's tests share: an executor and a pool, a directory of the test's own
//! under `CARGO_TARGET_TMPDIR`, the committed sources, and the binary run as a process.

#![allow(dead_code, reason = "each test binary uses part of this")]

use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use lactose_asset::Store;
use lactose_asset_api::{
    Asset, AssetCatalog, AssetId, AssetSet, AssetVersion, CookedAsset, ErasedLoader, LoadPriority,
    PinnedTable,
};
use lactose_cook::Published;
use lactose_io::{Io, IoConfig};
use lactose_renderer::{MaterialLoader, MeshLoader, TextureLoader};
use lactose_task::Executor;
use serde_json::{Value, json};

/// An executor, a pool and an empty directory of the test's own.
pub struct Env {
    pub executor: Executor,
    pub io: Io,
    pub dir: PathBuf,
}

impl Env {
    pub fn new(name: &str) -> Self {
        let executor = Executor::builder().build().expect("an executor");
        let platform = executor.platform().as_ref();
        let io = Io::start(platform, IoConfig::for_platform(platform)).expect("the pool");
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cook").join(name);
        // A previous run's files would be read as this run's.
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => panic!("{} not removed: {error}", dir.display()),
        }
        executor.block_on(io.create_dir_all(dir.clone())).expect("the test's directory");
        Self { executor, io, dir }
    }

    pub fn wait<F: Future>(&self, future: F) -> F::Output {
        self.executor.block_on(future)
    }

    /// Writes `files`, each a path below `root` and its content, in the order given.
    pub fn write_tree(&self, root: &Path, files: &[(&str, &[u8])]) {
        for (path, bytes) in files {
            let path = root.join(path);
            self.wait(self.io.create_dir_all(path.parent().unwrap())).unwrap();
            self.wait(self.io.replace(path, bytes.to_vec())).unwrap();
        }
    }

    /// [`write_tree`](Self::write_tree) for owned paths and contents.
    pub fn write_owned<'a>(
        &self,
        root: &Path,
        files: impl IntoIterator<Item = &'a (String, Vec<u8>)>,
    ) {
        for (path, bytes) in files {
            self.write_tree(root, &[(path.as_str(), bytes.as_slice())]);
        }
    }

    pub fn read(&self, path: &Path) -> Vec<u8> {
        self.wait(self.io.read_file(path)).unwrap()
    }
}

/// The committed sources: `characters/knight.gltf` and its buffer, `characters/knight.bin`.
pub fn sources() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("sources")
}

/// The committed knight source's bytes.
pub fn knight() -> Vec<u8> {
    std::fs::read(sources().join("characters").join("knight.gltf")).expect("the fixture")
}

/// The committed knight source's buffer, `knight.bin`: its inverse bind matrices and its
/// mesh.
pub fn knight_bin() -> Vec<u8> {
    std::fs::read(sources().join("characters").join("knight.bin")).expect("the fixture")
}

/// The committed image `name` of `tests/images`.
pub fn image(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("images").join(name);
    std::fs::read(path).expect("the fixture")
}

/// The loaders of the kinds a mesh source cooks to: mesh, material and texture.
pub fn renderer_loaders() -> Vec<ErasedLoader> {
    vec![
        ErasedLoader::new(MeshLoader),
        ErasedLoader::new(MaterialLoader),
        ErasedLoader::new(TextureLoader),
    ]
}

/// The pack at `pack`, mounted alone by a store of `loaders`, `id` requested and resolved,
/// and the table pinned as a region pins its assets: `id` and every asset it depends on,
/// transitively.
pub fn pin(env: &Env, pack: &Path, loaders: Vec<ErasedLoader>, id: AssetId) -> PinnedTable {
    let store = Store::new(env.executor.clone(), env.io.clone(), loaders).unwrap();
    env.wait(store.mount(pack)).expect("the pack mounts");
    store.request_newest(id, LoadPriority(0));
    env.wait(store.settled());
    let set: AssetSet = [id].into_iter().collect();
    let table = store.resolve(&set).ready().expect("the asset resolves");
    PinnedTable::pin(&store, &table).ready().expect("the asset pins")
}

/// The asset of `name` in `pinned`, of kind `T`.
pub fn pinned<T: Asset + Clone>(pinned: &PinnedTable, name: &str) -> T {
    let id = AssetId::from_name(name);
    let handle = pinned.handles().iter().find(|handle| handle.id() == id);
    let handle = handle.unwrap_or_else(|| panic!("{name} is pinned")).clone();
    (*handle.downcast::<T>().expect("an asset of its kind")).clone()
}

/// The version a cook publishes for `bytes` of kind `T` with `dependencies`. The version
/// hashes the header and the bytes, so a published version equal to it is the golden
/// bytes written.
pub fn version_of<T: Asset>(bytes: &[u8], dependencies: &[AssetId]) -> AssetVersion {
    CookedAsset::new::<T>(bytes.to_vec(), dependencies.iter().copied()).version()
}

/// What a cook published under `name`.
pub fn published<'a>(published: &'a [Published], name: &str) -> &'a Published {
    let found = published.iter().find(|asset| asset.name == name);
    found.unwrap_or_else(|| panic!("{name} is published"))
}

/// A glTF source built by a test: its JSON, and the one buffer its accessors read, written
/// beside it as `<file stem>.bin`.
pub struct Gltf {
    pub json: Value,
    pub bin: Vec<u8>,
}

impl Default for Gltf {
    fn default() -> Self {
        let json = json!({
            "asset": { "version": "2.0" },
            "nodes": [],
            "meshes": [],
            "accessors": [],
            "bufferViews": [],
        });
        Self { json, bin: Vec::new() }
    }
}

impl Gltf {
    /// An accessor of `values`, `FLOAT` components of `shape`, in a view of its own: its
    /// index.
    pub fn floats(&mut self, shape: &str, values: &[f32]) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
        let count = values.len() / components(shape);
        self.accessor(json!({ "componentType": 5126, "type": shape, "count": count }), &bytes)
    }

    /// An accessor of `values`, unsigned components of `component_type` (`UNSIGNED_BYTE`
    /// 5121, `UNSIGNED_SHORT` 5123 or `UNSIGNED_INT` 5125) of `shape`, in a view of its own:
    /// its index.
    pub fn integers(&mut self, shape: &str, component_type: u32, values: &[u32]) -> usize {
        let size = match component_type {
            5121 => 1,
            5123 => 2,
            _ => 4,
        };
        let bytes: Vec<u8> =
            values.iter().flat_map(|value| value.to_le_bytes()[..size].to_vec()).collect();
        let count = values.len() / components(shape);
        let accessor = json!({ "componentType": component_type, "type": shape, "count": count });
        self.accessor(accessor, &bytes)
    }

    fn accessor(&mut self, mut accessor: Value, bytes: &[u8]) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        let offset = self.bin.len();
        let view = json!({ "buffer": 0, "byteOffset": offset, "byteLength": bytes.len() });
        accessor["bufferView"] = json!(self.push("bufferViews", view));
        self.bin.extend_from_slice(bytes);
        self.push("accessors", accessor)
    }

    /// Pushes `value` onto the top-level list `list`, creating the list: its index.
    pub fn push(&mut self, list: &str, value: Value) -> usize {
        let object = self.json.as_object_mut().unwrap();
        let list = object.entry(list).or_insert_with(|| json!([])).as_array_mut().unwrap();
        list.push(value);
        list.len() - 1
    }

    /// The files of the source at `stem`, a path below the sources without `.gltf`: the
    /// JSON with its one buffer, `<file stem>.bin`, and the buffer.
    pub fn files(&self, stem: &str) -> Vec<(String, Vec<u8>)> {
        let mut json = self.json.clone();
        let file = stem.rsplit('/').next().unwrap();
        json["buffers"] = json!([{ "uri": format!("{file}.bin"), "byteLength": self.bin.len() }]);
        vec![
            (format!("{stem}.gltf"), serde_json::to_vec_pretty(&json).unwrap()),
            (format!("{stem}.bin"), self.bin.clone()),
        ]
    }
}

fn components(shape: &str) -> usize {
    match shape {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        _ => 4,
    }
}

/// The median of 101 timings of `call`, in microseconds.
pub fn median_us(mut call: impl FnMut()) -> f64 {
    let mut times: Vec<f64> = (0..101)
        .map(|_| {
            let start = Instant::now();
            call();
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[50]
}

/// Runs the `ricotta` binary on `sources` and `pack`, asserts it succeeded, and returns
/// what it printed.
pub fn run_binary(sources: &Path, pack: &Path) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_ricotta"))
        .arg(sources)
        .arg(pack)
        .output()
        .expect("ricotta runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "ricotta failed: {}\n{stderr}", output.status);
    assert!(stderr.is_empty(), "ricotta wrote to stderr: {stderr}");
    String::from_utf8(output.stdout).expect("UTF-8")
}
