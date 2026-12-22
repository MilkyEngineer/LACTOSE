//! The pipeline cache as a binary archive: the bytes a request brings checked and handed to
//! Metal through a private file, the pipelines found in the archive and added to it, and a new
//! archive of them made and serialised to bytes where one was added.
//!
//! Metal opens and writes an archive by a file's name alone, so both go through a file in the
//! per-user temporary directory that no other account can reach. While shader validation is on
//! no archive is made at all (`cache::shader_validation`).

use core::ffi::CStr;
use std::ffi::OsStr;
use std::fs::{File, Metadata, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use lactose_core::{Error, ErrorKind, Result};
use lactose_rhi_api::{CacheIdentity, CacheStart, open_cache, seal_cache};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSError, NSProcessInfo, NSString, NSURL};
use objc2_metal::{MTLBinaryArchive, MTLBinaryArchiveDescriptor, MTLDevice};

use crate::raw::{self, Device, Owned};
use crate::{cache, lock};

pub(crate) type BinaryArchive = ProtocolObject<dyn MTLBinaryArchive>;

/// What a driver call gives: its object, or Metal's error.
pub(crate) type Made<T> = core::result::Result<T, Retained<NSError>>;

/// The most bytes a serialised archive is read back at: as many as `lactose-app-client`
/// reads of its cache's file.
const MOST_BYTES: u64 = 64 << 20;

/// A pipeline's descriptor, given to the cache by the creation that made it. Where there is an
/// archive it is used under its lock alone from then on; where there is none, by that creation.
pub(crate) trait Descriptor: Send {
    /// Names the archive that the calls which take the descriptor look in, or none.
    fn look_in(&self, archive: Option<&BinaryArchive>);

    /// Adds the pipeline to `archive`, its code taken from the archive it looks in where that
    /// holds it, and compiled where it does not.
    fn add_to(&self, archive: &BinaryArchive) -> Made<()>;
}

/// The device's pipeline cache: the identity its bytes are sealed under, and the archive.
pub(crate) struct Cache {
    identity: Vec<u8>,
    keeping: Keeping,
}

/// What a device keeps its pipelines in, for its life.
enum Keeping {
    /// Shader validation is on: nothing, since Metal can crash as it opens an archive then,
    /// and one serialised then holds no pipeline that another process finds.
    Nothing,
    /// Nothing, for the reason given: there is no private directory, or Metal makes no archive.
    /// Not the seal of an empty payload, which a caller would store over what it has.
    Refused(String),
    /// An archive.
    Archive(Archive),
}

struct Archive {
    /// The per-user temporary directory, checked.
    directory: PathBuf,
    /// Opened from the request's bytes, so that its lookups are counted.
    loaded: bool,
    /// A leaf lock, held through each driver call that uses the archive: the SDK neither
    /// marks `MTLBinaryArchive` `NS_SWIFT_SENDABLE` nor says that threads may share one.
    held: Mutex<Held>,
}

struct Held {
    /// The archive that creations look in and add to. Once here it is not serialised: Metal
    /// cannot be relied on to write one that was in a file and gained a draw which shares a stage
    /// with one it holds, and leaves empty an archive it fails to write
    /// ([`rebuilt`](Self::rebuilt)).
    archive: Owned<BinaryArchive>,
    /// The cache's bytes as they last were in a file, loaded or serialised; empty before either.
    /// They are the answer until the archive gains a pipeline.
    bytes: Vec<u8>,
    /// Whether a pipeline was added since `bytes`. Cleared once a new archive's bytes are read
    /// back and not before: a write that fails at any step leaves all of this as it was, and the
    /// next makes its archive anew.
    grown: bool,
    /// The descriptor of each creation whose pipeline the archive holds, in the order they were
    /// made: what the next write holds. None names an archive but while a call looks in it.
    pipelines: Vec<Box<dyn Descriptor>>,
}

impl Held {
    /// Makes a new archive of the kept pipelines, their code taken from the one looked in.
    fn rebuilt(&self, device: &Device) -> Result<Owned<BinaryArchive>> {
        let whole = binary_archive(device, None)?;
        for pipeline in &self.pipelines {
            pipeline.look_in(Some(&self.archive));
            let added = pipeline.add_to(&whole);
            pipeline.look_in(None);
            added.map_err(|error| failed("a pipeline's add to a new archive", &error))?;
        }
        Ok(whole)
    }
}

/// The stages of a creation the archive was asked for, by what it said; none where nothing was
/// loaded, as the counts then mean nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stages {
    pub(crate) hits: u64,
    pub(crate) misses: u64,
}

impl Cache {
    /// Opens a request's bytes for a device: `Empty` for none, `Loaded` where they pass
    /// [`open_cache`]'s checks and Metal opens their archive (or they hold none), `Rejected`
    /// otherwise, with an archive that starts empty. Whatever fails, the device is made.
    pub(crate) fn open(device: &Device, adapter: &str, bytes: &[u8]) -> (Self, CacheStart) {
        // SAFETY: a getter of the process's one `NSProcessInfo`, which any thread may read.
        let system = unsafe { NSProcessInfo::processInfo().operatingSystemVersionString() };
        let identity = cache::identity(
            &system.to_string(),
            adapter,
            raw::apple_family(device),
            &raw::architecture(device),
        );
        let directory = (!shader_validation()).then(user_temporary_directory);
        Self::open_in(device, identity, directory, bytes)
    }

    /// [`open`](Self::open) with the identity made and the directory looked for, or `None`
    /// for it while shader validation is on.
    fn open_in(
        device: &Device,
        identity: Vec<u8>,
        directory: Option<Result<PathBuf>>,
        bytes: &[u8],
    ) -> (Self, CacheStart) {
        // Before any of the bytes reach a file or Metal.
        let payload = (!bytes.is_empty()).then(|| open_cache(bytes, CacheIdentity(&identity)).ok());
        // What the bytes start where no archive can be opened from them.
        let without = match payload {
            None => CacheStart::Empty,
            Some(Some([])) => CacheStart::Loaded,
            Some(_) => CacheStart::Rejected,
        };
        let payload = payload.flatten().unwrap_or_default();
        let archive = directory.map(|directory| Archive::open(device, directory?, payload));
        let (keeping, start) = match archive {
            None => (Keeping::Nothing, without),
            Some(Err(error)) => (Keeping::Refused(error.message().to_owned()), without),
            Some(Ok(archive)) => {
                let start = if archive.loaded { CacheStart::Loaded } else { without };
                (Keeping::Archive(archive), start)
            }
        };
        (Self { identity, keeping }, start)
    }

    /// Makes a pipeline of `stages` stages from its descriptor, out of the archive where it
    /// holds it. `make` is told whether to look in the archive the descriptor then names, and
    /// must fail where that lacks the pipeline; otherwise it compiles.
    ///
    /// The cache takes the descriptor, so that the thread which made it keeps no use of it, and
    /// keeps it where the archive holds the pipeline. The archive's lock is held throughout, so
    /// that no other thread uses the archive during these calls, and no write replaces it while
    /// the descriptor names it. A pipeline Metal will not add is made all the same, and is
    /// compiled again by the next process.
    pub(crate) fn pipeline<D: Descriptor + 'static, S>(
        &self,
        stages: u64,
        descriptor: D,
        make: impl Fn(&D, bool) -> Made<S>,
    ) -> (Made<S>, Stages) {
        let Keeping::Archive(archive) = &self.keeping else {
            return (make(&descriptor, false), Stages::default());
        };
        let mut held = lock(&archive.held);
        let counted = if archive.loaded { stages } else { 0 };
        // Before the first bytes the archive holds what this device added and no more, and a
        // lookup would only cost a cold start's creations.
        if !held.bytes.is_empty() {
            descriptor.look_in(Some(&held.archive));
            let found = make(&descriptor, true);
            descriptor.look_in(None);
            if found.is_ok() {
                held.pipelines.push(Box::new(descriptor));
                return (found, Stages { hits: counted, misses: 0 });
            }
        }
        let made = make(&descriptor, false);
        if made.is_ok() && descriptor.add_to(&held.archive).is_ok() {
            held.grown = true;
            held.pipelines.push(Box::new(descriptor));
        }
        (made, Stages { hits: 0, misses: counted })
    }

    /// The cache's bytes, sealed under the device's identity: of an empty payload while shader
    /// validation is on, and before the archive holds a pipeline, which Metal does not
    /// serialise. Where a pipeline was added since the last bytes, those of a new archive of
    /// every pipeline `device`, the cache's, made or found, which takes the old one's place.
    pub(crate) fn seal(&self, device: &Device) -> Result<Vec<u8>> {
        let archive = match &self.keeping {
            Keeping::Nothing => return seal_cache(CacheIdentity(&self.identity), &[]),
            Keeping::Refused(why) => {
                return Err(Error::new(ErrorKind::Io, format!("no pipeline cache is kept: {why}")));
            }
            Keeping::Archive(archive) => archive,
        };
        let mut held = lock(&archive.held);
        if held.grown {
            let whole = held.rebuilt(device)?;
            held.bytes = serialise(&whole, &archive.directory)?;
            held.archive = whole;
            held.grown = false;
        }
        seal_cache(CacheIdentity(&self.identity), &held.bytes)
    }
}

impl Archive {
    /// Makes one of the archive in `payload`, or an empty one where `payload` is empty or Metal
    /// does not open it.
    fn open(device: &Device, directory: PathBuf, payload: &[u8]) -> Result<Self> {
        let opened = (!payload.is_empty()).then(|| load(device, &directory, payload).ok());
        let (archive, bytes, loaded) = match opened.flatten() {
            Some(archive) => (archive, payload.to_vec(), true),
            None => (binary_archive(device, None)?, Vec::new(), false),
        };
        let held = Mutex::new(Held { archive, bytes, grown: false, pipelines: Vec::new() });
        Ok(Self { directory, loaded, held })
    }
}

/// Whether this process runs under shader validation, by the two variables that turn it on.
fn shader_validation() -> bool {
    let validation = std::env::var_os("MTL_SHADER_VALIDATION");
    let wrapper = std::env::var_os("METAL_DEVICE_WRAPPER_TYPE");
    cache::shader_validation(validation.as_deref(), wrapper.as_deref())
}

/// Makes an archive: of the file at `path`, or an empty one.
fn binary_archive(device: &Device, path: Option<&Path>) -> Result<Owned<BinaryArchive>> {
    let desc = MTLBinaryArchiveDescriptor::new();
    if let Some(path) = path {
        desc.setUrl(Some(&*file_url(path)?));
    }
    device
        .newBinaryArchiveWithDescriptor_error(&desc)
        .map(Owned::new)
        .map_err(|error| failed("newBinaryArchiveWithDescriptor:error:", &error))
}

/// Opens an archive's bytes through a private copy, which is removed before this returns:
/// Metal keeps the file it opened, and finds every pipeline with its name gone (verification
/// row 263). So the copy's life rests on no drop of the device, which a loss can leak.
fn load(device: &Device, directory: &Path, payload: &[u8]) -> Result<Owned<BinaryArchive>> {
    let mut copy = PrivateFile::create(directory)?;
    copy.file.write_all(payload).map_err(|error| private(format!("a private file: {error}")))?;
    binary_archive(device, Some(&copy.path))
}

/// Serialises `archive`, made in this process and never yet in a file, through a private file,
/// and returns the file's bytes.
fn serialise(archive: &BinaryArchive, directory: &Path) -> Result<Vec<u8>> {
    check_directory(directory)?;
    // Metal writes beside the name and renames over it, keeping the mode of what is there: the
    // file made first keeps the name from being taken, by a link above all, which Metal
    // crashes on, and the archive from being readable by others.
    let target = PrivateFile::create(directory)?;
    archive
        .serializeToURL_error(&*file_url(&target.path)?)
        .map_err(|error| failed("serializeToURL:error:", &error))?;
    read_back(&target.path)
}

fn file_url(path: &Path) -> Result<Retained<NSURL>> {
    let path =
        path.to_str().ok_or_else(|| private("the per-user temporary directory is not UTF-8"))?;
    // SAFETY: a constructor of a live string's path, which the URL copies.
    Ok(unsafe { NSURL::fileURLWithPath_isDirectory(&NSString::from_str(path), false) })
}

/// The error of a private file or its directory that is not as this module needs it. No
/// message names the directory, which is under the user's name.
fn private(what: impl Into<String>) -> Error {
    Error::new(ErrorKind::Io, what.into())
}

/// The error of a call on an archive. Metal's own text names files under the user's
/// directories, so its domain and code stand for it.
fn failed(call: &str, error: &NSError) -> Error {
    private(format!("{call} failed, {} {}", error.domain(), error.code()))
}

/// The user this process acts as.
fn user() -> u32 {
    // SAFETY: a plain call, which takes nothing and cannot fail.
    unsafe { libc::geteuid() }
}

/// The directory the system gives this user's processes for temporary files, checked. Asked of
/// the C library: `TMPDIR`, which `std::env::temp_dir` and Foundation read first, is the
/// environment's to set.
fn user_temporary_directory() -> Result<PathBuf> {
    let name = libc::_CS_DARWIN_USER_TEMP_DIR;
    // SAFETY: a null buffer of no bytes asks for the value's length alone, its NUL counted.
    let len = unsafe { libc::confstr(name, core::ptr::null_mut(), 0) };
    let mut bytes = vec![0_u8; len];
    // SAFETY: the call writes at most `bytes.len()` bytes into the live buffer.
    let written = unsafe { libc::confstr(name, bytes.as_mut_ptr().cast(), bytes.len()) };
    let value = CStr::from_bytes_until_nul(&bytes).ok().filter(|_| written == len);
    let Some(value) = value.map(CStr::to_bytes).filter(|value| !value.is_empty()) else {
        return Err(private("the system names no per-user temporary directory"));
    };
    let directory = PathBuf::from(OsStr::from_bytes(value));
    check_directory(&directory)?;
    Ok(directory)
}

/// Checks that `directory` is one only this user can reach into. The directories above it are
/// the system's, and are not checked.
fn check_directory(directory: &Path) -> Result<()> {
    // Without a separator at its end, which would have a link at the name followed.
    let directory: PathBuf = directory.components().collect();
    let metadata = std::fs::symlink_metadata(directory)
        .map_err(|error| private(format!("the per-user temporary directory: {error}")))?;
    if private_directory(&metadata, user()) {
        Ok(())
    } else {
        Err(private("the per-user temporary directory is not this user's alone"))
    }
}

/// Whether what `metadata` was read of, no link followed, is a directory of `user`'s that
/// nobody else may read, write or search.
fn private_directory(metadata: &Metadata, user: u32) -> bool {
    metadata.is_dir() && metadata.uid() == user && metadata.mode() & 0o077 == 0
}

/// Whether an open file is a regular one of `user`'s, under one name.
fn own_file(metadata: &Metadata, user: u32) -> bool {
    metadata.is_file() && metadata.uid() == user && metadata.nlink() == 1
}

/// A file made new in the private directory, readable by this user alone, and removed as this
/// is dropped. A process that aborts before the drop leaves it.
struct PrivateFile {
    path: PathBuf,
    file: File,
}

impl PrivateFile {
    /// Makes one under a name of the process's id and 64 bits that differ for each call and
    /// that another process cannot predict, keyed by the process's random hasher keys.
    fn create(directory: &Path) -> Result<Self> {
        static CALLS: AtomicU64 = AtomicU64::new(0);
        // Relaxed: only that no two calls draw one number matters.
        let drawn = RandomState::new().hash_one(CALLS.fetch_add(1, Ordering::Relaxed));
        let name = format!("lactose-rhi-metal-{}-{drawn:016x}", std::process::id());
        Self::create_at(directory.join(name))
    }

    /// Makes one at `path`, where nothing may be yet. The tests fix `path` through it.
    fn create_at(path: PathBuf) -> Result<Self> {
        // `create_new` refuses a name that is taken, a link at it dangling or not.
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|error| private(format!("a private file: {error}")))?;
        let made = Self { path, file };
        #[cfg(test)]
        tests::MADE.set(tests::MADE.get() + 1);
        let metadata =
            made.file.metadata().map_err(|error| private(format!("a private file: {error}")))?;
        if own_file(&metadata, user()) && metadata.mode() & 0o777 == 0o600 {
            Ok(made)
        } else {
            Err(private("a private file is not this user's alone"))
        }
    }
}

impl Drop for PrivateFile {
    fn drop(&mut self) {
        // One that is gone already, or cannot be removed, holds nothing up.
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The bytes of the file Metal wrote at `path`: a regular one of this user's under one name,
/// no link followed and no FIFO waited on, of at most [`MOST_BYTES`].
fn read_back(path: &Path) -> Result<Vec<u8>> {
    let unread = |error: std::io::Error| private(format!("the serialised archive: {error}"));
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(unread)?;
    let metadata = file.metadata().map_err(unread)?;
    if !own_file(&metadata, user()) {
        return Err(private("the serialised archive is not a file of this user's alone"));
    }
    let length = metadata.len();
    if length > MOST_BYTES {
        return Err(Error::new(
            ErrorKind::ResourceExhausted,
            format!("a binary archive of {length} bytes, past the {MOST_BYTES} a cache may hold"),
        ));
    }
    let mut bytes = Vec::with_capacity(length as usize);
    file.take(length).read_to_end(&mut bytes).map_err(unread)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use core::cell::Cell;
    use std::fs::DirBuilder;
    use std::os::unix::fs::{DirBuilderExt, symlink};
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::sync::{Arc, Weak};

    use lactose_rhi_api::{
        ComputePipelineDesc, ComputePipelineHandle, CookedShader, Device as _, DeviceRequest,
        HEAP_SLOTS_DEFAULT, Message, MessageSink, SAMPLERS_DEFAULT, ShaderStage, ShaderTarget,
        StageDesc,
    };

    use objc2_metal::MTLLibrary;

    use super::*;
    use crate::device::{MetalDevice, Shared};
    use crate::pipeline::{self, Reads};

    std::thread_local! {
        /// The private files this thread made.
        pub(super) static MADE: Cell<usize> = const { Cell::new(0) };
    }

    /// A directory of `mode` the test makes in the per-user temporary directory, removed with
    /// all in it as this is dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str, mode: u32) -> Self {
            let drawn = RandomState::new().hash_one(name);
            let path = user_temporary_directory()
                .expect("the per-user temporary directory")
                .join(format!("lactose-rhi-metal-test-{name}-{drawn:016x}"));
            DirBuilder::new().mode(0o700).create(&path).expect("a directory");
            set_mode(&path, mode);
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            set_mode(&self.0, 0o700);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Sets a mode past the process's umask.
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("the mode");
    }

    /// Verification row 263: nothing between the backend's check of a payload and Metal's read
    /// of it is another account's to change.
    #[test]
    fn the_directory_and_the_private_file_are_this_users_alone() {
        let directory = user_temporary_directory().expect("the per-user temporary directory");
        let metadata = std::fs::symlink_metadata(directory.components().collect::<PathBuf>())
            .expect("its metadata");
        assert!(metadata.is_dir() && !metadata.is_symlink());
        assert_eq!((metadata.uid(), metadata.mode() & 0o077), (user(), 0));

        let file = PrivateFile::create(&directory).expect("a private file");
        assert_eq!(file.path.parent(), Some(&*directory.components().collect::<PathBuf>()));
        let metadata = std::fs::symlink_metadata(&file.path).expect("its metadata");
        assert!(metadata.is_file());
        assert_eq!(metadata.mode() & 0o7777, 0o600);
        assert_eq!((metadata.uid(), metadata.nlink()), (user(), 1));
        assert!(own_file(&metadata, user()));
        assert!(!own_file(&metadata, user() + 1), "another user's file is taken");

        let taken = PrivateFile::create_at(file.path.clone());
        assert!(taken.is_err(), "a name that is taken is taken again");
        assert!(file.path.exists(), "the refusal removed the file that has the name");
        let path = file.path.clone();
        drop(file);
        assert!(std::fs::symlink_metadata(path).is_err(), "the file is left");
    }

    #[test]
    fn a_link_at_a_private_files_name_is_refused_and_its_target_left_as_it_was() {
        let scratch = Scratch::new("link", 0o700);
        let (target, name) = (scratch.0.join("target"), scratch.0.join("name"));
        std::fs::write(&target, b"kept").expect("the target");
        symlink(&target, &name).expect("a link");
        assert!(PrivateFile::create_at(name.clone()).is_err());
        assert_eq!(std::fs::read(&target).expect("the target"), b"kept");
        assert!(read_back(&name).is_err(), "a link is read through");
        // A link to nothing is refused as well, and makes no file where it points.
        std::fs::remove_file(&target).expect("the target removed");
        assert!(PrivateFile::create_at(name).is_err());
        assert!(!target.exists());
    }

    #[test]
    fn a_directory_others_can_reach_a_link_and_anothers_are_refused() {
        let own = Scratch::new("own", 0o700);
        check_directory(&own.0).expect("a directory of mode 0700");
        for mode in [0o755, 0o750, 0o710, 0o701, 0o770, 0o704, 0o702] {
            let open = Scratch::new("open", mode);
            assert!(check_directory(&open.0).is_err(), "a directory of mode {mode:o} is taken");
        }
        let links = Scratch::new("links", 0o700);
        let link = links.0.join("link");
        symlink(&own.0, &link).expect("a link");
        assert!(check_directory(&link).is_err(), "a link to a private directory is taken");
        // With a separator at its end the name is of what the link points to.
        assert!(check_directory(&link.join("")).is_err(), "a link's name ending in `/` is taken");
        let file = links.0.join("file");
        std::fs::write(&file, b"").expect("a file");
        set_mode(&file, 0o600);
        assert!(check_directory(&file).is_err(), "a file is taken");
        assert!(check_directory(&links.0.join("absent")).is_err());

        let metadata = std::fs::symlink_metadata(&own.0).expect("its metadata");
        assert!(private_directory(&metadata, user()));
        assert!(!private_directory(&metadata, user() + 1), "another user's directory is taken");
    }

    #[test]
    fn a_serialised_archive_is_read_whole_and_one_past_the_bound_is_refused_by_its_size() {
        let scratch = Scratch::new("bound", 0o700);
        let file = PrivateFile::create(&scratch.0).expect("a private file");
        (&file.file).write_all(b"archive").expect("the bytes");
        assert_eq!(read_back(&file.path).expect("the bytes"), b"archive");
        // A sparse file, whose bytes take no room.
        file.file.set_len(MOST_BYTES + 1).expect("the length");
        let error = read_back(&file.path).expect_err("a file past the bound");
        assert_eq!(error.kind(), ErrorKind::ResourceExhausted);
        assert!(error.message().contains("67108865"), "{error}");
        file.file.set_len(3).expect("the length");
        std::fs::hard_link(&file.path, scratch.0.join("second")).expect("a second name");
        assert!(read_back(&file.path).is_err(), "a file of two names is read");
    }

    struct Silent;

    impl MessageSink for Silent {
        fn message(&self, message: &Message<'_>) {
            panic!("the device sent {message:?}");
        }
    }

    fn request(pipeline_cache: Vec<u8>) -> DeviceRequest {
        DeviceRequest {
            adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
            surface: None,
            heap_slots: HEAP_SLOTS_DEFAULT,
            samplers: SAMPLERS_DEFAULT,
            pipeline_cache,
            messages: Arc::new(Silent),
        }
    }

    fn device(pipeline_cache: &[u8]) -> MetalDevice {
        MetalDevice::new(request(pipeline_cache.to_vec()))
            .expect("a Metal device of the required set")
    }

    /// A kernel that writes `word`, another for each word.
    fn source(word: u32) -> String {
        format!("kernel void main0(device uint* out [[buffer(0)]]) {{ out[0] = {word}; }}")
    }

    /// Makes the pipeline of the kernel that writes `word`.
    fn kernel(device: &MetalDevice, word: u32) -> ComputePipelineHandle {
        let shader = CookedShader {
            stage: ShaderStage::Compute,
            target: ShaderTarget::Msl,
            entry: "main0".to_owned(),
            code: source(word).into_bytes(),
            heap: None,
            constants: Vec::new(),
            push_bytes: 0,
            inputs: 0,
            outputs: 0,
            workgroup: Some([1, 1, 1]),
            varyings: Vec::new(),
        };
        let stage = StageDesc { shader: &shader, constants: &[] };
        device
            .create_compute_pipeline(&ComputePipelineDesc { label: "archive", stage })
            .expect("a pipeline")
    }

    /// What the pipeline of [`kernel`] is held to read, by the reflection its creation gave.
    fn reads(device: &MetalDevice, pipeline: ComputePipelineHandle) -> Reads {
        device.shared().compute.resolve(pipeline).expect("a live pipeline").reads
    }

    /// The archive a cache keeps, with its lock not held.
    fn kept(cache: &Cache) -> &Archive {
        let Keeping::Archive(archive) = &cache.keeping else { panic!("the device keeps none") };
        archive
    }

    /// A descriptor of no pipeline, which checks at each use that the lock of its device's
    /// archive is held.
    struct Stand {
        shared: Weak<Shared>,
        seen: Arc<Seen>,
    }

    /// What the cache did with a [`Stand`].
    #[derive(Default)]
    struct Seen {
        uses: AtomicUsize,
        /// Whether it names an archive, and whether it did as it was last added to one.
        names: AtomicBool,
        named: AtomicBool,
        /// Whether its adds fail.
        refuses: AtomicBool,
    }

    impl Seen {
        /// The uses since the last call, whether an add took the code from an archive, and
        /// whether the descriptor names one still.
        fn take(&self) -> (usize, bool, bool) {
            let named = self.named.swap(false, Ordering::Relaxed);
            (self.uses.swap(0, Ordering::Relaxed), named, self.names.load(Ordering::Relaxed))
        }
    }

    /// A lookup's miss, or an add's refusal.
    fn refusal() -> Retained<NSError> {
        NSError::new(1, objc2_foundation::ns_string!("refused"))
    }

    impl Stand {
        fn used(&self) {
            let shared = self.shared.upgrade().expect("the device");
            assert!(kept(&shared.cache).held.try_lock().is_err(), "the archive's lock is let go");
            self.seen.uses.fetch_add(1, Ordering::Relaxed);
        }
    }

    impl Descriptor for Stand {
        fn look_in(&self, archive: Option<&BinaryArchive>) {
            self.used();
            self.seen.names.store(archive.is_some(), Ordering::Relaxed);
        }

        fn add_to(&self, _: &BinaryArchive) -> Made<()> {
            self.used();
            self.seen.named.store(self.seen.names.load(Ordering::Relaxed), Ordering::Relaxed);
            if self.seen.refuses.load(Ordering::Relaxed) { Err(refusal()) } else { Ok(()) }
        }
    }

    /// The files of this process the backend left in the per-user temporary directory.
    fn left() -> usize {
        let of_this = format!("lactose-rhi-metal-{}-", std::process::id());
        let directory = user_temporary_directory().expect("the per-user temporary directory");
        std::fs::read_dir(directory)
            .expect("its entries")
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&of_this))
            .count()
    }

    /// The cache's start and its counts of a device's stages.
    fn stats(device: &MetalDevice) -> (CacheStart, u64, u64) {
        let stats = device.pipeline_stats();
        (stats.cache, stats.stage_hits, stats.stage_misses)
    }

    /// The archive's files through the life of a process's devices: none under shader
    /// validation; else one a load and one a serialise that has something to write, each gone
    /// once Metal has read or written it, whatever becomes of the device.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn the_copy_is_made_new_and_removed_once_the_archive_is_made() {
        let first = device(&[]);
        assert_eq!(stats(&first), (CacheStart::Empty, 0, 0));
        let nothing = first.pipeline_cache().expect("the cache before any pipeline");
        assert_eq!((MADE.get(), left()), (0, 0));
        let made = kernel(&first, 1);
        let pushed = Reads { push: true, heap: false };
        assert_eq!(reads(&first, made), pushed, "the reflection of a pipeline compiled");
        let sealed = first.pipeline_cache().expect("the cache");
        if shader_validation() {
            assert_eq!(sealed, nothing, "an archive was serialised under shader validation");
            assert_eq!(stats(&device(&sealed)), (CacheStart::Loaded, 0, 0));
            assert_eq!((MADE.get(), left()), (0, 0), "a file was made under shader validation");
            return;
        }
        assert!(sealed.len() > nothing.len(), "the archive holds nothing");
        assert_eq!((MADE.get(), left()), (1, 0), "the serialised file");

        // The file is there while Metal opens it, and what the archive holds outlives it.
        let opened = raw::open(&request(Vec::new()), false).expect("a device");
        let directory = user_temporary_directory().expect("the per-user temporary directory");
        let identity = &first.shared().cache.identity;
        let parts: Vec<&[u8]> = identity.split(|&byte| byte == 0).collect();
        let family = raw::apple_family(&opened.device).to_string();
        let architecture = raw::architecture(&opened.device);
        let of_device =
            [first.info().adapter.as_bytes(), family.as_bytes(), architecture.as_bytes()];
        assert_eq!(parts[2..], of_device, "what the cache is sealed under");
        let payload = open_cache(&sealed, CacheIdentity(identity)).expect("the payload");
        let mut copy = PrivateFile::create(&directory).expect("the copy");
        copy.file.write_all(payload).expect("the copy's bytes");
        let made = binary_archive(&opened.device, Some(&copy.path));
        assert_eq!((MADE.get(), left()), (2, 1));
        drop(copy);
        assert_eq!(left(), 0, "the copy outlives its guard");
        drop(made.expect("the archive"));

        // A second device while the first lives, and a third once the second is lost and never
        // dropped, as a loss may leave it.
        let second = device(&sealed);
        assert_eq!((MADE.get(), left()), (3, 0), "the second device's copy");
        let found = kernel(&second, 1);
        assert_eq!(stats(&second), (CacheStart::Loaded, 1, 0));
        assert_eq!(reads(&second, found), pushed, "the reflection of a pipeline found");
        second.shared().mark_lost();
        assert!(second.pipeline_cache().is_err(), "a lost device gives its cache");
        core::mem::forget(second);
        let third = device(&sealed);
        assert_eq!((MADE.get(), left()), (4, 0), "the third device's copy");
        kernel(&third, 1);
        assert_eq!(stats(&third), (CacheStart::Loaded, 1, 0));

        // Nothing is written again until the archive gains a pipeline, though one it holds is
        // made again.
        kernel(&first, 1);
        for (device, name) in [(&first, "the first"), (&third, "the third")] {
            for _ in 0..2 {
                assert!(device.pipeline_cache().expect("the cache") == sealed, "{name}'s cache");
            }
        }
        assert_eq!((MADE.get(), left()), (4, 0), "an archive that gained nothing was written");
        assert_eq!(stats(&first), (CacheStart::Empty, 0, 0), "a cold device counts its lookups");
        for device in [&first, &third] {
            kernel(device, 2);
            let grown = device.pipeline_cache().expect("the cache with a pipeline more");
            let warm = super::tests::device(&grown);
            kernel(&warm, 1);
            kernel(&warm, 2);
            assert_eq!(stats(&warm), (CacheStart::Loaded, 2, 0));
        }
        assert_eq!((MADE.get(), left()), (8, 0));
    }

    /// The archive's lock is held at every use of a descriptor and of the archive, by a creation
    /// and by a write; a write takes the code from the archive looked in; and a descriptor names
    /// none once either is done, whether it did what it was for or failed.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn a_descriptor_is_used_under_the_lock_and_names_no_archive_after() {
        if shader_validation() {
            println!(
                "a_descriptor_is_used_under_the_lock_and_names_no_archive_after: skipped, no \
                 archive is made under shader validation"
            );
            return;
        }
        let device = device(&[]);
        kernel(&device, 1);
        let sealed = device.pipeline_cache().expect("the cache");
        let cache = &device.shared().cache;
        let archive = kept(cache);
        let state = || {
            let held = lock(&archive.held);
            (held.pipelines.len(), held.grown)
        };
        assert_eq!((state(), MADE.get()), ((1, false), 1));

        let seen = Arc::new(Seen::default());
        let calls = Cell::new(0);
        let creation = |finds: bool| {
            let stand = Stand { shared: Arc::downgrade(device.shared()), seen: Arc::clone(&seen) };
            let (made, stages) = cache.pipeline(1, stand, |stand: &Stand, find| {
                assert!(archive.held.try_lock().is_err(), "the archive's lock is let go");
                assert_eq!(stand.seen.names.load(Ordering::Relaxed), find, "what is looked in");
                calls.set(calls.get() + 1);
                if find && !finds { Err(refusal()) } else { Ok(()) }
            });
            assert!(made.is_ok());
            assert_eq!(stages, Stages::default(), "a cold device counts its lookups");
            calls.replace(0)
        };

        // Named, not found, named no more, compiled, and refused by the add: nothing is kept.
        seen.refuses.store(true, Ordering::Relaxed);
        assert_eq!((creation(false), seen.take()), (2, (3, false, false)));
        assert_eq!(state(), (1, false), "a pipeline Metal would not add is kept");
        assert!(device.pipeline_cache().expect("the cache") == sealed);
        assert_eq!(MADE.get(), 1, "an archive that gained nothing was written");
        // Added, and refused by the add to the new archive, which leaves all as it was.
        seen.refuses.store(false, Ordering::Relaxed);
        assert_eq!((creation(false), seen.take()), (2, (3, false, false)));
        assert_eq!(state(), (2, true));
        seen.refuses.store(true, Ordering::Relaxed);
        for _ in 0..2 {
            let error = device.pipeline_cache().expect_err("a write that lacks a pipeline");
            assert_eq!(error.kind(), ErrorKind::Io);
            assert_eq!(seen.take(), (3, true, false));
            assert_eq!((state(), MADE.get()), ((2, true), 1));
        }
        // Written, then found, which is kept for the next write and asks for none.
        seen.refuses.store(false, Ordering::Relaxed);
        device.pipeline_cache().expect("the cache");
        assert_eq!((seen.take(), state(), MADE.get()), ((3, true, false), (2, false), 2));
        assert_eq!((creation(true), seen.take()), (1, (2, false, false)));
        assert_eq!(state(), (3, false));
    }

    /// Metal's own failure to serialise, here of a new archive that nothing went into, leaves the
    /// archive looked in where it was: Metal empties the one it fails to write.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn an_archive_metal_fails_to_write_does_not_take_the_place_of_the_one_looked_in() {
        if shader_validation() {
            println!(
                "an_archive_metal_fails_to_write_does_not_take_the_place_of_the_one_looked_in: \
                 skipped, no archive is made under shader validation"
            );
            return;
        }
        let device = device(&[]);
        let archive = kept(&device.shared().cache);
        let looked_in = || {
            let held = lock(&archive.held);
            (core::ptr::from_ref::<BinaryArchive>(&held.archive).addr(), held.grown)
        };
        let stand = Stand { shared: Arc::downgrade(device.shared()), seen: Arc::default() };
        assert!(device.shared().cache.pipeline(1, stand, |_, _| Ok(())).0.is_ok());
        let before = looked_in();
        assert!(before.1);
        let error = device.pipeline_cache().expect_err("an archive of nothing");
        assert!(error.message().starts_with("serializeToURL:error: failed, "), "{error}");
        assert_eq!((looked_in(), left()), (before, 0));
        // With a pipeline that goes in, the next write is whole.
        kernel(&device, 1);
        let warm = super::tests::device(&device.pipeline_cache().expect("the cache"));
        kernel(&warm, 1);
        assert_eq!(stats(&warm), (CacheStart::Loaded, 1, 0));
    }

    /// A write that fails leaves the next one everything: what was loaded and found, and what
    /// was added before the failure and after. What was loaded and not asked for leaves the
    /// cache.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn a_write_that_fails_leaves_the_next_one_every_pipeline() {
        if shader_validation() {
            println!(
                "a_write_that_fails_leaves_the_next_one_every_pipeline: skipped, no archive is \
                 made under shader validation"
            );
            return;
        }
        let opened = raw::open(&request(Vec::new()), false).expect("a device");
        let device = &*opened.device;
        let own = Scratch::new("write", 0o700);
        let cache = |bytes: &[u8]| {
            Cache::open_in(device, b"an identity".to_vec(), Some(Ok(own.0.clone())), bytes)
        };
        // The stages found and missed as the kernel that writes `word` is made through `cache`.
        let kernel = |cache: &Cache, word| {
            let library = device
                .newLibraryWithSource_options_error(&NSString::from_str(&source(word)), None)
                .expect("a library");
            let function =
                library.newFunctionWithName(&NSString::from_str("main0")).expect("its kernel");
            let (made, stages) = pipeline::compute_state(cache, device, "archive", &function);
            made.expect("a pipeline");
            (stages.hits, stages.misses)
        };
        let (cold, start) = cache(&[]);
        assert_eq!(start, CacheStart::Empty);
        kernel(&cold, 1);
        kernel(&cold, 2);
        let sealed = cold.seal(device).expect("the cache");

        let (warm, start) = cache(&sealed);
        assert_eq!(start, CacheStart::Loaded);
        assert_eq!(kernel(&warm, 1), (1, 0));
        assert_eq!(kernel(&warm, 3), (0, 1));
        set_mode(&own.0, 0o755);
        for _ in 0..2 {
            let error = warm.seal(device).expect_err("a write into a directory others can reach");
            assert_eq!(error.kind(), ErrorKind::Io);
        }
        assert_eq!(kernel(&warm, 4), (0, 1));
        assert_eq!(kernel(&warm, 3), (1, 0), "a pipeline added before the failure");
        set_mode(&own.0, 0o700);
        let written = warm.seal(device).expect("the cache");
        assert!(warm.seal(device).expect("the cache again") == written);

        let (next, start) = cache(&written);
        assert_eq!(start, CacheStart::Loaded);
        let found = [1, 3, 4, 2].map(|word| kernel(&next, word));
        assert_eq!(found, [(1, 0), (1, 0), (1, 0), (0, 1)]);
        assert_eq!(std::fs::read_dir(&own.0).expect("the directory's entries").count(), 0);
    }

    /// The error of a call on an archive holds Metal's domain and code and not its text, which
    /// names files under the user's directories.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn an_archives_errors_name_no_path() {
        if shader_validation() {
            println!(
                "an_archives_errors_name_no_path: skipped, no archive is made under shader \
                 validation"
            );
            return;
        }
        let opened = raw::open(&request(Vec::new()), false).expect("a device");
        let own = Scratch::new("errors", 0o700);
        let empty = binary_archive(&opened.device, None).expect("an empty archive");
        let unwritten = serialise(&empty, &own.0).expect_err("an archive of nothing");
        let absent = binary_archive(&opened.device, Some(&own.0.join("absent")));
        let unopened = absent.err().expect("an archive of no file");
        for error in [unwritten, unopened] {
            assert_eq!(error.kind(), ErrorKind::Io);
            let (_, why) = error.message().split_once(" failed, ").expect("the call that failed");
            let code = why.strip_prefix("MTLBinaryArchiveDomain ").expect("the error's domain");
            assert!(code.parse::<i64>().is_ok(), "more than a domain and a code");
        }
    }

    /// Bytes that fail a check make no copy, and neither do any where there is no private
    /// directory; there the cache is an error to the caller, who keeps what it has.
    #[test]
    #[ignore = "needs a Metal device: cargo xtask gpu"]
    fn bytes_that_fail_a_check_and_a_directory_others_can_reach_make_no_copy() {
        let opened = raw::open(&request(Vec::new()), false).expect("a device");
        let identity = b"an identity".to_vec();
        // A payload no archive is made of below: Metal never sees it.
        let sealed = seal_cache(CacheIdentity(&identity), b"a payload").expect("sealed");
        let open = Scratch::new("reached", 0o755);
        let device = &*opened.device;
        let refused = || Some(check_directory(&open.0).map(|()| open.0.clone()));
        let (kept, start) = Cache::open_in(device, identity.clone(), refused(), &sealed);
        assert_eq!(start, CacheStart::Rejected);
        assert_eq!(kept.seal(device).map_err(|error| error.kind()), Err(ErrorKind::Io));
        let (_, start) = Cache::open_in(device, identity.clone(), refused(), &[]);
        assert_eq!(start, CacheStart::Empty);

        let (kept, start) = Cache::open_in(device, identity.clone(), None, &sealed);
        assert_eq!(start, CacheStart::Rejected, "an archive under shader validation");
        let empty = kept.seal(device).expect("the cache");
        assert_eq!(empty, seal_cache(CacheIdentity(&identity), &[]).expect("sealed"));
        let (_, start) = Cache::open_in(device, identity.clone(), None, &empty);
        assert_eq!(start, CacheStart::Loaded, "a seal of no payload");
        assert_eq!(MADE.get(), 0);

        if shader_validation() {
            return;
        }
        let own = Scratch::new("own", 0o700);
        let directory = || Some(Ok(own.0.clone()));
        let mut flipped = sealed;
        flipped[0] ^= 1;
        let (kept, start) = Cache::open_in(device, identity.clone(), directory(), &flipped);
        assert_eq!((start, MADE.get()), (CacheStart::Rejected, 0));
        assert_eq!(kept.seal(device).expect("the cache"), empty, "an archive that holds nothing");
        // A pipeline is added, and the directory opened to others before the seal.
        let library = device
            .newLibraryWithSource_options_error(&NSString::from_str(&source(1)), None)
            .expect("a library");
        let function =
            library.newFunctionWithName(&NSString::from_str("main0")).expect("its kernel");
        pipeline::compute_state(&kept, device, "archive", &function).0.expect("made");
        set_mode(&own.0, 0o755);
        assert_eq!(kept.seal(device).map_err(|error| error.kind()), Err(ErrorKind::Io));
        assert_eq!(MADE.get(), 0, "a file was made in a directory others can reach");
    }
}
