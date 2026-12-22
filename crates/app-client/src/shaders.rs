//! The cooked shaders and the pipeline cache file (`crates/app/README.md`, "What
//! `lactose-app-client` wires", step 3). The shaders are `tools/cook`'s output for
//! `shaders/`, one file `<source>.<entry>.<extension>` each for the backend's extension
//! (`msl` or `spirv`), in the directory the binary is given: `cargo xtask gpu` writes it
//! under `target/gpu/shaders`.

use std::collections::hash_map::RandomState;
use std::fs::{File, OpenOptions};
use std::hash::BuildHasher;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use lactose_core::{Error, ErrorKind, Result};
use lactose_renderer::{CullShaders, GBufferDesc, LightingShaders, SceneShaders, StagePair};
use lactose_rhi_api::CookedShader;

use crate::run::Backend;

/// The stages the client's pipelines are made from.
pub struct CookedShaders {
    /// The renderer's scatter pass.
    pub scatter: CookedShader,
    /// The renderer's triangle pass, its vertex stage.
    pub vertex: CookedShader,
    /// The renderer's triangle pass, its fragment stage.
    pub fragment: CookedShader,
    /// The present thread's pass (`shaders/client/present.slang`), its vertex stage.
    pub present_vertex: CookedShader,
    /// The present thread's pass, its fragment stage.
    pub present_fragment: CookedShader,
    /// The stages of a client with a scene, or `None` for a client that shows none.
    pub scene: Option<SceneStages>,
}

/// Every stage the renderer's descriptions of a scene take, beside the triangle pass's:
/// `SceneShaders`', the skinning's among them, `GBufferDesc`'s and `LightingShaders`'; and
/// the terrain's two.
pub struct SceneStages {
    /// The scatter pass's tag dispatch.
    pub tag: CookedShader,
    /// The scatter pass's vacate dispatch.
    pub vacate: CookedShader,
    /// The skinning pre-pass.
    pub skin: CookedShader,
    /// The cull pass's reset.
    pub reset: CookedShader,
    /// The cull.
    pub cull: CookedShader,
    /// The cull pass's finish.
    pub finish: CookedShader,
    /// The compaction.
    pub compact: CookedShader,
    /// The G-buffer's pair.
    pub g_buffer: CookedPair,
    /// The depth-only pair.
    pub depth_only: CookedPair,
    /// The forward pair.
    pub forward: CookedPair,
    /// The lights' binning.
    pub bin: CookedShader,
    /// The lighting's pair.
    pub lighting: CookedPair,
    /// The terrain's pair.
    pub terrain: CookedPair,
}

/// A vertex stage and the fragment stage it is drawn with.
pub struct CookedPair {
    /// The vertex stage.
    pub vertex: CookedShader,
    /// The fragment stage.
    pub fragment: CookedShader,
}

impl CookedPair {
    /// The pair as the renderer's and the terrain's descriptions take it.
    pub(crate) fn pair(&self) -> StagePair<'_> {
        StagePair { vertex: &self.vertex, fragment: &self.fragment }
    }
}

impl CookedShaders {
    /// The shaders in `directory` that `backend` makes its pipelines from: each stage's
    /// file of the backend's extension ([`Backend::shader_extension`]). With `scene`, the
    /// stages of a client with a scene too; without it no file of theirs is opened.
    ///
    /// # Errors
    ///
    /// A file that cannot be read, or that does not decode as a cooked shader, named.
    pub fn read(directory: &Path, backend: Backend, scene: bool) -> Result<Self> {
        let files = Files { directory, extension: backend.shader_extension() };
        Ok(Self {
            scatter: files.stage("renderer/scatter.cs_main")?,
            vertex: files.stage("renderer/triangle.vs_main")?,
            fragment: files.stage("renderer/triangle.fs_main")?,
            present_vertex: files.stage("client/present.vs_main")?,
            present_fragment: files.stage("client/present.fs_main")?,
            scene: if scene { Some(SceneStages::read(&files)?) } else { None },
        })
    }
}

impl SceneStages {
    fn read(files: &Files<'_>) -> Result<Self> {
        Ok(Self {
            tag: files.stage("renderer/tag.cs_main")?,
            vacate: files.stage("renderer/vacate.cs_main")?,
            skin: files.stage("renderer/skin.cs_main")?,
            reset: files.stage("renderer/reset.cs_main")?,
            cull: files.stage("renderer/cull.cs_main")?,
            finish: files.stage("renderer/finish.cs_main")?,
            compact: files.stage("renderer/compact.cs_main")?,
            g_buffer: files.pair("renderer/gbuffer")?,
            depth_only: files.pair("renderer/depth_only")?,
            forward: files.pair("renderer/forward")?,
            bin: files.stage("renderer/bin.cs_main")?,
            lighting: files.pair("renderer/lighting")?,
            terrain: files.pair("terrain/terrain")?,
        })
    }

    /// The scene's stages as `SceneDesc::shaders` takes them: the tag, the vacate, the
    /// skinning and the cull.
    pub(crate) fn scene(&self) -> SceneShaders<'_> {
        SceneShaders {
            tag: &self.tag,
            vacate: &self.vacate,
            skin: Some(&self.skin),
            cull: Some(CullShaders {
                reset: &self.reset,
                cull: &self.cull,
                finish: &self.finish,
                compact: &self.compact,
            }),
        }
    }

    /// The G-buffer with the lighting, of `lights` lights a frame.
    pub(crate) fn g_buffer(&self, lights: u32) -> GBufferDesc<'_> {
        GBufferDesc {
            g_buffer: self.g_buffer.pair(),
            lighting: Some(LightingShaders {
                depth_only: self.depth_only.pair(),
                forward: self.forward.pair(),
                bin: &self.bin,
                lighting: self.lighting.pair(),
            }),
            lights,
        }
    }
}

/// The directory the stages' files are read from, and the backend's extension.
struct Files<'a> {
    directory: &'a Path,
    extension: &'static str,
}

impl Files<'_> {
    /// The stage `name`, `<source>.<entry>`. A file that is missing or does not decode is
    /// refused by its path.
    fn stage(&self, name: &str) -> Result<CookedShader> {
        let path = self.directory.join(format!("{name}.{}", self.extension));
        let bytes = std::fs::read(&path).map_err(|error| {
            Error::new(ErrorKind::NotFound, format!("{}: {error}", path.display()))
        })?;
        CookedShader::decode(&bytes)
            .map_err(|error| Error::new(error.kind(), format!("{}: {error}", path.display())))
    }

    /// The vertex and the fragment stage of `source`.
    fn pair(&self, source: &str) -> Result<CookedPair> {
        Ok(CookedPair {
            vertex: self.stage(&format!("{source}.vs_main"))?,
            fragment: self.stage(&format!("{source}.fs_main"))?,
        })
    }
}

/// The most bytes the cache file holds: 64 MiB. A file past it loads as none, and bytes past
/// it are not stored. The cache of 96 pipelines was 1,500,043 bytes under MoltenVK and 835,897
/// under KosmicKrisp (`docs/verification.md`, the row on MoltenVK and KosmicKrisp), so the
/// bound holds some 4,000 pipelines at MoltenVK's rate.
const MOST_BYTES: u64 = 64 << 20;

/// `FILE_FLAG_OPEN_REPARSE_POINT` (`WinBase.h`): the open takes a reparse point itself, not
/// what it names. The Windows SDK's value, as `windows-sys` carries it under its feature
/// `Win32_Storage_FileSystem`, which is not named here: it would give `windows-sys` a feature
/// in this binary's boundary tree that `lactose-app-headless`'s lacks (`cargo xtask features`).
#[cfg(windows)]
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;

/// `FILE_ATTRIBUTE_REPARSE_POINT` (`winnt.h`), from the same header as [`OPEN_REPARSE_POINT`]
/// and for the same reason.
#[cfg(windows)]
const REPARSE_POINT: u32 = 0x0400;

/// The pipeline cache file: last run's bytes for the device's constructor, and the device's
/// bytes written back after the pipelines are made. The backend checks what it is handed and
/// starts empty from bytes it rejects (`PipelineStats::cache`).
///
/// The file's bytes reach the driver as its own once the seal passes, so it is to rest where
/// only the user can write (D167), which this type does not check. Another who can write
/// its directory chooses the bytes the driver is handed: `load` reads a regular file alone,
/// opened without following a link or waiting on a FIFO, and `store` writes through a file
/// it creates new. On Windows that writer can still stall the open of the cache, which both
/// make, and perhaps `store`'s rename, without bound, by an oplock it holds on the file it
/// planted; std offers no flag against it, and it is verification row 256's to close.
pub struct PipelineCache {
    path: PathBuf,
}

impl PipelineCache {
    /// The cache kept at `path`.
    #[must_use]
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The file's bytes: empty where there is no file, it cannot be read, or what the path
    /// names is not a regular file of at most 64 MiB. The open follows no link at the path's
    /// last component and does not wait on a FIFO; the type and the length checked are the
    /// opened file's. On Windows the open can still wait without bound on an oplock another
    /// holds on the file ([`PipelineCache`]).
    #[must_use]
    pub fn load(&self) -> Vec<u8> {
        read_bounded(&self.path).unwrap_or_default()
    }

    /// Writes `bytes` to the file, through a file beside it renamed over it, so that a run
    /// cut short leaves the old bytes or the new and never a mixture. The file beside it is
    /// created new, under a name drawn for the call; a run cut short may leave it behind.
    /// A file that holds `bytes` already, read as [`load`](Self::load) reads it, is left as it
    /// is.
    ///
    /// # Errors
    ///
    /// More than 64 MiB of `bytes`; a path that names no file; the file system's, among
    /// them a name beside the file that is already taken, a link included.
    pub fn store(&self, bytes: &[u8]) -> Result<()> {
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MOST_BYTES {
            return Err(Error::new(
                ErrorKind::ResourceExhausted,
                format!("{}: {} bytes, past {MOST_BYTES}", self.path.display(), bytes.len()),
            ));
        }
        // Held to the file as it now stands and not to what `load` gave, so that one taken away
        // or replaced since is written.
        if read_bounded(&self.path).is_some_and(|held| held == bytes) {
            return Ok(());
        }
        if let Some(parent) = self.path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|error| io(&self.path, &error))?;
        }
        self.store_through(&self.partial()?, bytes)
    }

    /// The name `store` writes through: the file's own with a suffix of 64 bits that
    /// differ for each call and that another process cannot predict, keyed by the
    /// process's random hasher keys.
    fn partial(&self) -> Result<PathBuf> {
        static CALLS: AtomicU64 = AtomicU64::new(0);
        let mut name = self
            .path
            .file_name()
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::InvalidData,
                    format!("{}: names no file", self.path.display()),
                )
            })?
            .to_os_string();
        let drawn = RandomState::new().hash_one(CALLS.fetch_add(1, Ordering::Relaxed));
        name.push(format!(".{drawn:016x}.partial"));
        Ok(self.path.with_file_name(name))
    }

    /// `store` through the file `partial`, which this creates new and removes again on any
    /// failure after that. The tests fix `partial` through it.
    fn store_through(&self, partial: &Path, bytes: &[u8]) -> Result<()> {
        // `create_new` refuses a name that is taken, a link at it dangling or not, so
        // nothing a writer of the directory planted there is written through.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(partial)
            .map_err(|error| io(partial, &error))?;
        let written = file.write_all(bytes);
        // Closed before the rename, which Windows refuses for an open file.
        drop(file);
        written.and_then(|()| std::fs::rename(partial, &self.path)).map_err(|error| {
            let _ = std::fs::remove_file(partial);
            io(&self.path, &error)
        })
    }
}

/// The bytes of the regular file at `path`, of at most [`MOST_BYTES`]; `None` for anything
/// else.
fn read_bounded(path: &Path) -> Option<Vec<u8>> {
    let file = open_unfollowed(path).ok()?;
    // The opened file's type and length: a check of the path before the open races with a
    // writer that swaps a FIFO or a link in after it.
    let metadata = file.metadata().ok()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & REPARSE_POINT != 0 {
            return None;
        }
    }
    let length = metadata.len();
    if !metadata.is_file() || length > MOST_BYTES {
        return None;
    }
    // Read to the length the open saw, so a file that grows after it is not read on.
    let mut bytes = Vec::with_capacity(usize::try_from(length).ok()?);
    file.take(length).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// `path` opened to read, without following a link at its last component and without
/// waiting on a FIFO. On Unix the flags are `libc`'s for the target. On Windows a reparse
/// point stands for a link, and is opened itself and refused by its attribute; a named pipe
/// lives in the pipe file system's namespace (`\\.\pipe\`), never at a path in a disk
/// volume's directory, and a link to one is refused unfollowed. The open still waits, with
/// no timeout, for the holder of an oplock on the file to acknowledge its break, and a
/// writer of the directory can hold one on a file it planted. `FILE_COMPLETE_IF_OPLOCKED`,
/// which would refuse the wait, is an `NtCreateFile` option that `custom_flags` cannot pass;
/// verification row 256 owns the residual.
fn open_unfollowed(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(OPEN_REPARSE_POINT);
    }
    options.open(path)
}

/// A file system error at `path`.
fn io(path: &Path, error: &std::io::Error) -> Error {
    Error::new(ErrorKind::Io, format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use lactose_core::ErrorKind;
    use lactose_rhi_api::{CookedShader, ShaderStage, ShaderTarget};

    use super::{CookedShaders, MOST_BYTES, PipelineCache};
    use crate::run::Backend;

    /// The stages a client with no scene reads, by name, in `CookedShaders`' order.
    const PLAIN: [&str; 5] = [
        "renderer/scatter.cs_main",
        "renderer/triangle.vs_main",
        "renderer/triangle.fs_main",
        "client/present.vs_main",
        "client/present.fs_main",
    ];

    /// The stages a client with a scene reads after them, in `SceneStages`' order.
    const SCENE: [&str; 18] = [
        "renderer/tag.cs_main",
        "renderer/vacate.cs_main",
        "renderer/skin.cs_main",
        "renderer/reset.cs_main",
        "renderer/cull.cs_main",
        "renderer/finish.cs_main",
        "renderer/compact.cs_main",
        "renderer/gbuffer.vs_main",
        "renderer/gbuffer.fs_main",
        "renderer/depth_only.vs_main",
        "renderer/depth_only.fs_main",
        "renderer/forward.vs_main",
        "renderer/forward.fs_main",
        "renderer/bin.cs_main",
        "renderer/lighting.vs_main",
        "renderer/lighting.fs_main",
        "terrain/terrain.vs_main",
        "terrain/terrain.fs_main",
    ];

    /// A directory of a cooked file for each of `names`, its module the stage's own name, so
    /// that a stage read from another's file shows.
    fn cooked(test: &str, names: &[&str]) -> PathBuf {
        let root = directory(test);
        for name in names {
            let shader = CookedShader {
                stage: ShaderStage::Compute,
                target: ShaderTarget::Msl,
                entry: "main".to_owned(),
                code: name.as_bytes().to_vec(),
                heap: None,
                constants: Vec::new(),
                push_bytes: 0,
                inputs: 0,
                outputs: 0,
                workgroup: Some([1, 1, 1]),
                varyings: Vec::new(),
            };
            let path = root.join(format!("{name}.msl"));
            std::fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
            std::fs::write(path, shader.encode().expect("a cooked shader")).expect("the file");
        }
        root
    }

    /// Each stage is read from its own file. A client with no scene opens the five alone, and
    /// one with a scene is refused where only those are, by the name of the first it lacks.
    #[test]
    fn each_stage_is_read_from_its_own_file_and_a_scene_s_with_a_scene_alone() {
        let all: Vec<&str> = PLAIN.iter().chain(&SCENE).copied().collect();
        let root = cooked("stages", &all);
        let read = CookedShaders::read(&root, Backend::Metal, true).expect("the stages");
        let scene = read.scene.as_ref().expect("a scene's stages");
        let stages = [
            &read.scatter,
            &read.vertex,
            &read.fragment,
            &read.present_vertex,
            &read.present_fragment,
            &scene.tag,
            &scene.vacate,
            &scene.skin,
            &scene.reset,
            &scene.cull,
            &scene.finish,
            &scene.compact,
            &scene.g_buffer.vertex,
            &scene.g_buffer.fragment,
            &scene.depth_only.vertex,
            &scene.depth_only.fragment,
            &scene.forward.vertex,
            &scene.forward.fragment,
            &scene.bin,
            &scene.lighting.vertex,
            &scene.lighting.fragment,
            &scene.terrain.vertex,
            &scene.terrain.fragment,
        ];
        let names = stages.map(|stage| std::str::from_utf8(&stage.code).expect("a name"));
        assert_eq!(names[..], all[..]);
        std::fs::remove_dir_all(&root).expect("the test's directory removed");

        let root = cooked("stages-plain", &PLAIN);
        let read = CookedShaders::read(&root, Backend::Metal, false).expect("the five");
        assert!(read.scene.is_none());
        let refused = CookedShaders::read(&root, Backend::Metal, true).err().expect("no scene's");
        assert!(refused.to_string().contains("tag.cs_main.msl"), "{refused}");
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// Each stage's file taken away, then each cut short, is refused by its name.
    #[test]
    fn a_stage_whose_file_is_missing_or_does_not_decode_is_refused_by_name() {
        let all: Vec<&str> = PLAIN.iter().chain(&SCENE).copied().collect();
        let root = cooked("stages-refused", &all);
        for name in all {
            let path = root.join(format!("{name}.msl"));
            let bytes = std::fs::read(&path).expect("the file");
            let refused = |kind: ErrorKind| {
                let error = CookedShaders::read(&root, Backend::Metal, true).err();
                let error = error.unwrap_or_else(|| panic!("{name} is not missed"));
                assert_eq!(error.kind(), kind, "{name}: {error}");
                let file = path.file_name().expect("a name").to_string_lossy();
                assert!(error.to_string().contains(&*file), "{name}: {error}");
            };
            std::fs::remove_file(&path).expect("the file removed");
            refused(ErrorKind::NotFound);
            std::fs::write(&path, &bytes[..bytes.len() / 2]).expect("a file cut short");
            refused(ErrorKind::InvalidData);
            std::fs::write(&path, &bytes).expect("the file again");
        }
        CookedShaders::read(&root, Backend::Metal, true).expect("every file again");
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// A directory of the test's own, made empty.
    fn directory(test: &str) -> PathBuf {
        let directory = std::env::temp_dir()
            .join(format!("lactose-app-client-cache-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("the test's directory");
        directory
    }

    /// A link at `at` to `target`; false where Windows refuses the caller one (with neither
    /// the privilege nor developer mode), and the test then has nothing to plant; where `CI`
    /// is set it fails instead.
    fn link(target: &Path, at: &Path) -> bool {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, at).expect("a link");
        #[cfg(windows)]
        if let Err(error) = std::os::windows::fs::symlink_file(target, at) {
            // ERROR_PRIVILEGE_NOT_HELD. A run by hand may skip; CI may not, since a skip
            // passes unseen there.
            assert_eq!(error.raw_os_error(), Some(1314), "a link: {error}");
            assert!(std::env::var_os("CI").is_none(), "no link privilege in CI: {error}");
            eprintln!("no link planted: {error}");
            return false;
        }
        true
    }

    /// The names in `directory`, sorted.
    fn names(directory: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(directory)
            .expect("the directory's entries")
            .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A link planted at the very name the store opens, to a file of the user's outside the
    /// cache's directory, is not written through: the store fails, the file keeps its bytes,
    /// the link stays as planted and no cache is made. The name is fixed through the seam,
    /// so the store passes by how it opens the name, not by which name it draws.
    #[test]
    fn a_link_at_the_temporary_name_is_not_written_through() {
        let root = directory("store-link");
        let (shared, private) = (root.join("shared"), root.join("private"));
        std::fs::create_dir_all(&shared).expect("the cache's directory");
        std::fs::create_dir_all(&private).expect("the user's directory");
        let victim = private.join("victim.txt");
        std::fs::write(&victim, b"the user's own file").expect("the user's file");
        let partial = shared.join("pipeline-cache.bin.partial");
        if !link(&victim, &partial) {
            return;
        }
        let cache = PipelineCache::at(shared.join("pipeline-cache.bin"));
        let stored = cache.store_through(&partial, b"the device's bytes");
        let kept = std::fs::read_to_string(&victim).expect("the user's file");
        assert_eq!(kept, "the user's own file", "the store wrote through the link");
        let error = stored.expect_err("a link at the temporary name is refused");
        assert_eq!(error.kind(), ErrorKind::Io);
        assert_eq!(std::fs::read_link(&partial).expect("the planted link"), victim);
        assert_eq!(names(&shared), ["pipeline-cache.bin.partial"]);
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// A dangling link at the name the store opens is not followed to make its target.
    #[test]
    fn a_dangling_link_at_the_temporary_name_is_not_followed() {
        let root = directory("store-dangling");
        let absent = root.join("absent.txt");
        let partial = root.join("pipeline-cache.bin.partial");
        if !link(&absent, &partial) {
            return;
        }
        let cache = PipelineCache::at(root.join("pipeline-cache.bin"));
        assert!(cache.store_through(&partial, b"the device's bytes").is_err());
        assert!(!absent.exists(), "the link's target was made");
        assert_eq!(names(&root), ["pipeline-cache.bin.partial"]);
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// A regular file already at the name the store opens is refused and left as it was.
    #[test]
    fn a_taken_temporary_name_is_refused_and_left_alone() {
        let root = directory("store-taken");
        let partial = root.join("pipeline-cache.bin.partial");
        std::fs::write(&partial, b"another's file").expect("the file at the name");
        let cache = PipelineCache::at(root.join("pipeline-cache.bin"));
        assert!(cache.store_through(&partial, b"the device's bytes").is_err());
        assert_eq!(std::fs::read(&partial).expect("the file at the name"), b"another's file");
        assert_eq!(names(&root), ["pipeline-cache.bin.partial"]);
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// A rename that fails, over a directory at the cache's path, removes the temporary file
    /// the store made.
    #[test]
    fn a_failed_store_removes_its_temporary_file() {
        let root = directory("store-removes");
        let path = root.join("pipeline-cache.bin");
        std::fs::create_dir_all(path.join("inside")).expect("a directory at the cache's path");
        let error = PipelineCache::at(&path).store(b"the device's bytes").expect_err("a rename");
        assert_eq!(error.kind(), ErrorKind::Io);
        assert_eq!(names(&root), ["pipeline-cache.bin"]);
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// Each call draws a name of its own beside the cache.
    #[test]
    fn each_store_draws_its_own_temporary_name() {
        let cache = PipelineCache::at(Path::new("caches").join("pipeline-cache.bin"));
        let (first, second) = (cache.partial().expect("a name"), cache.partial().expect("a name"));
        assert_ne!(first, second);
        for name in [&first, &second] {
            assert_eq!(name.parent(), Some(Path::new("caches")));
            let name = name.file_name().expect("a file name").to_string_lossy();
            assert!(name.starts_with("pipeline-cache.bin.") && name.ends_with(".partial"));
        }
        assert!(PipelineCache::at("").partial().is_err());
    }

    /// Bytes a store wrote load back byte for byte, a second store replaces them, and no
    /// temporary file is left.
    #[test]
    fn a_stored_file_loads_back_byte_for_byte() {
        let root = directory("round-trip");
        let cache = PipelineCache::at(root.join("made").join("pipeline-cache.bin"));
        assert!(cache.load().is_empty(), "no file loads no bytes");
        let first: Vec<u8> = (0..1_500_043_u32).flat_map(u32::to_le_bytes).collect();
        cache.store(&first).expect("the first store");
        assert_eq!(cache.load(), first);
        cache.store(b"the second run's bytes").expect("the second store");
        assert_eq!(cache.load(), b"the second run's bytes");
        assert_eq!(names(&root.join("made")), ["pipeline-cache.bin"]);
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// A link at the cache's path is no file that holds the bytes, though what it names does:
    /// the store replaces it, and leaves what it named.
    #[test]
    fn a_link_at_the_cache_is_replaced_though_its_target_holds_the_bytes() {
        let root = directory("store-over-link");
        let target = root.join("elsewhere.bin");
        std::fs::write(&target, b"the device's bytes").expect("the link's target");
        let path = root.join("pipeline-cache.bin");
        if !link(&target, &path) {
            return;
        }
        let cache = PipelineCache::at(&path);
        cache.store(b"the device's bytes").expect("the store");
        assert_eq!(cache.load(), b"the device's bytes");
        assert_eq!(names(&root), ["elsewhere.bin", "pipeline-cache.bin"]);
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// Bytes past the bound are not stored, and nothing is made.
    #[test]
    fn bytes_past_the_bound_are_not_stored() {
        let root = directory("store-bound");
        let cache = PipelineCache::at(root.join("pipeline-cache.bin"));
        let past = vec![0; usize::try_from(MOST_BYTES).expect("the bound") + 1];
        let error = cache.store(&past).expect_err("bytes past the bound");
        assert_eq!(error.kind(), ErrorKind::ResourceExhausted);
        assert!(names(&root).is_empty());
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// A file at the bound loads whole; one byte past it loads none.
    #[test]
    fn a_file_past_the_bound_loads_no_bytes() {
        let root = directory("load-bound");
        let path = root.join("pipeline-cache.bin");
        let file = std::fs::File::create(&path).expect("the cache file");
        file.set_len(MOST_BYTES).expect("the file at the bound");
        let loaded = PipelineCache::at(&path).load();
        assert_eq!(u64::try_from(loaded.len()).expect("a length"), MOST_BYTES);
        file.set_len(MOST_BYTES + 1).expect("the file past the bound");
        drop(file);
        assert!(PipelineCache::at(&path).load().is_empty());
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// A directory at the cache's path loads no bytes.
    #[test]
    fn a_directory_at_the_cache_loads_no_bytes() {
        let root = directory("load-directory");
        let path = root.join("pipeline-cache.bin");
        std::fs::create_dir_all(&path).expect("a directory at the cache's path");
        assert!(PipelineCache::at(&path).load().is_empty());
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// A link at the cache's path loads no bytes, though what it names is a regular file of
    /// a cache's bytes.
    #[test]
    fn a_link_at_the_cache_loads_no_bytes() {
        let root = directory("load-link");
        let target = root.join("elsewhere.bin");
        std::fs::write(&target, b"a cache's bytes").expect("the link's target");
        let path = root.join("pipeline-cache.bin");
        if !link(&target, &path) {
            return;
        }
        assert!(PipelineCache::at(&path).load().is_empty());
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// A link at the cache's path to an endless device loads no bytes and returns.
    #[cfg(unix)]
    #[test]
    fn a_link_to_an_endless_device_loads_no_bytes() {
        let root = directory("load-device");
        let path = root.join("pipeline-cache.bin");
        assert!(link(Path::new("/dev/zero"), &path));
        assert!(PipelineCache::at(&path).load().is_empty());
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }

    /// A FIFO at the cache's path loads no bytes, at once: the open does not wait for a
    /// writer. A load that blocks fails the test after ten seconds, and is then released.
    #[cfg(unix)]
    #[test]
    fn a_fifo_at_the_cache_loads_no_bytes_at_once() {
        use std::sync::mpsc;
        use std::time::Duration;

        let root = directory("load-fifo");
        let path = root.join("pipeline-cache.bin");
        let made = std::process::Command::new("mkfifo").arg(&path).status().expect("mkfifo");
        assert!(made.success(), "mkfifo: {made}");
        let (sender, receiver) = mpsc::channel();
        let cache = PipelineCache::at(&path);
        std::thread::spawn(move || sender.send(cache.load()).expect("the test waits"));
        match receiver.recv_timeout(Duration::from_secs(10)) {
            Ok(bytes) => assert!(bytes.is_empty()),
            Err(error) => {
                // A writer's open ends the load's, so the thread does not outlive the test.
                let _ = std::fs::OpenOptions::new().write(true).open(&path);
                panic!("the load on a FIFO had not returned after ten seconds: {error}");
            }
        }
        std::fs::remove_dir_all(&root).expect("the test's directory removed");
    }
}
