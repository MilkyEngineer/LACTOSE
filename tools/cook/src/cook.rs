//! A directory of sources cooked into one pack (`README.md`, "The command line"), and sources
//! held in memory cooked by the same code (`README.md`, "Sources held in memory").

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Included, Unbounded};
use std::path::Path;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use lactose_asset::{PackBuilder, Storage};
use lactose_asset_api::{
    Asset, AssetId, AssetKind, AssetRef, AssetVersion, CookedAsset, CookedHeader, IoBudget, Loader,
    Processor,
};
use lactose_core::{Error, ErrorKind, Result};
use lactose_io::{EntryKind, Io};
use lactose_presentation::{RenderClipLoader, RenderSkeletonLoader};
use lactose_renderer::{MaterialLoader, Mesh, MeshLoader, TextureLoader};
use lactose_rhi_api::COOKED_SHADER_VERSION;

use crate::collision::collision_export;
use crate::geometry::{self, Geometry};
use crate::gltf::{Document, invalid};
use crate::material::TextureRequest;
use crate::mesh::{self, MESH};
use crate::region::{self, CookedMesh};
use crate::render_clip::{self, RENDER_CLIP};
use crate::render_skeleton::{self, RENDER_SKELETON};
use crate::scene::Scene;
use crate::shader::{self, LINK, MODULES, Slang, Source};
use crate::skeleton::SkeletonProcessor;
use crate::texture;

/// The file name ending of a glTF source, which the cooker cooks to a skeleton, a mesh, or
/// both (`README.md`, "Several kinds from one source").
const SOURCE: &str = ".gltf";
/// The file name ending of a binary glTF, which the cooker refuses.
const BINARY: &str = ".glb";
/// The file name ending of a Slang source: a shader, a link module or an imported module.
const SLANG: &str = ".slang";
/// The file name ending of a scene source, which the cooker cooks to its regions (`README.md`,
/// "The scene source").
const SCENE: &str = ".scene";
/// The kind of a cooked shader, whose bytes are `CookedShader::encode`'s and whose format
/// version is `COOKED_SHADER_VERSION`.
pub const SHADER_KIND: AssetKind = AssetKind::from_name("rhi::shader");
/// The ending of the asset name of a cooked skeleton, in place of [`SOURCE`].
const SKELETON: &str = ".skeleton";
/// The file name ending of a pack: the one that places a file in the cooked pack set
/// (`lactose_asset::pack_set`).
const PACK: &str = ".pack";
/// How every asset is stored: zstd at a fixed level, so the bytes are a function of the
/// sources and of the build alone.
const STORAGE: Storage = Storage::Zstd { level: 3 };

/// The shader toolchain a cook runs, and where it also writes each shader's code.
#[derive(Clone, Copy, Debug)]
pub struct Shaders<'a> {
    /// The pinned `slangc`, checked.
    pub slang: &'a Slang,
    /// A directory that also receives each cooked shader's code alone, the SPIR-V module,
    /// the MSL or the metallib, as the file `<directory>/<asset name>`; or `None`.
    pub code: Option<&'a Path>,
    /// A directory that also receives each cooked shader whole, as `CookedShader::encode`
    /// wrote it and `CookedShader::decode` reads it, as the file `<directory>/<asset name>`;
    /// or `None`.
    pub cooked: Option<&'a Path>,
}

/// One asset a cook wrote: its name, the ID that name hashes to (`AssetId::from_name`) and
/// the version the pack holds.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Published {
    /// The asset name (`README.md`, "Asset names"): the source's path below the sources
    /// directory, `/`-separated, its `.gltf` ending replaced by `.skeleton`, by `.mesh`, or
    /// for a material by `.<index>.material`; a texture's, its image's path with `.png`
    /// replaced by `.srgb.texture` or `.linear.texture`; a shader's, its `.slang` ending
    /// replaced by `.<entry>.<target>` (`README.md`, "The shader kind").
    pub name: String,
    /// `AssetId::from_name(&name)`.
    pub id: AssetId,
    /// The content hash of the cooked asset (`CookedHeader::version_of`).
    pub version: AssetVersion,
}

/// Cooks every `.gltf` file under `sources`, at any depth, to a skeleton, or to a mesh, its
/// materials and their textures, or to both (`README.md`, "Several kinds from one source"),
/// and every shader source with `shaders`' toolchain to a shader for each entry point and
/// target, and writes them all as one pack at `pack`, replacing the file by rename and
/// creating its directory. Returns what it wrote, in byte order of the names.
///
/// Every file request goes through `io`, so the future is driven by `Executor::block_on` or
/// awaited on an executor; the shader toolchain runs as subprocesses on the thread that
/// polls it, reading the sources itself. Nothing is written unless every source cooks; the
/// code files of [`Shaders::code`] are written before the pack. Fails with:
/// `InvalidData` if `pack`'s file name does not end in `.pack`, for a file or directory
/// name below `sources` that is not UTF-8, for a source the processor or the shader checks
/// refuse (the message starts with the source's path below `sources`, then names the node
/// or the entry point), for a link module with no shader beside it, and for two names
/// that hash to one ID or a name that hashes to `AssetId::NONE`, for assets whose
/// dependencies form a cycle, for a region's collision over
/// `lactose_physics_api::REGION_COLLISION_BYTES`, and for any asset of more cooked bytes than
/// `IoBudget::STREAMED` has in flight, which a store under that budget never loads;
/// `Unsupported` for a `.glb` file, an entry that is neither a
/// file nor a directory (a symbolic link among them), and a source a mesh's reading refuses
/// so, a JPEG image among them; `NotFound` if `sources` holds no `.gltf` and no shader
/// source, a shader source and `shaders` is `None`, or a source's URI, or a scene source's
/// heights file, names no file below `sources` in exactly its case; and whatever `io` reports.
pub async fn cook(
    io: &Io,
    sources: &Path,
    pack: &Path,
    shaders: Option<Shaders<'_>>,
) -> Result<Vec<Published>> {
    if !pack.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.ends_with(PACK)) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("the pack's file name ends in `{PACK}`, which {} does not", pack.display()),
        ));
    }
    let read = Sources::Directory { io, root: sources };
    let listed = list(read).await?;
    if listed.gltf.is_empty() && listed.shaders.is_empty() && listed.scene.is_none() {
        return Err(Error::new(
            ErrorKind::NotFound,
            format!("no `{SOURCE}`, `{SLANG}` or `{SCENE}` file under {}", sources.display()),
        ));
    }
    let mut gltf = gltf_assets(read, &listed).await?;
    gltf.extend(scene_assets(read, &listed, &gltf).await?);
    let mut assets: Vec<_> = gltf.into_iter().map(|(name, cooked)| (name, cooked, None)).collect();
    if let Some(first) = listed.shaders.first() {
        let Some(shaders) = shaders else {
            return Err(Error::new(
                ErrorKind::NotFound,
                format!(
                    "{}: a shader source, and the cook was given no slangc: `cargo xtask slang` \
                     installs the pinned release",
                    first.path
                ),
            ));
        };
        for source in &listed.shaders {
            for cooked in shader::cook(shaders.slang, sources, source)? {
                let bytes = cooked.shader.encode().map_err(at(&cooked.name))?;
                let whole = shaders.cooked.map(|_| bytes.clone());
                let asset = CookedAsset {
                    header: CookedHeader::new(SHADER_KIND, COOKED_SHADER_VERSION, []),
                    bytes,
                };
                fits(&cooked.name, &asset).map_err(at(&source.path))?;
                assets.push((cooked.name, asset, Some((cooked.shader.code, whole))));
            }
        }
    }
    assets.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let ids = identify(assets.iter().map(|(name, cooked, _)| (name.as_str(), cooked)))?;
    let mut builder = PackBuilder::new();
    let mut published = Vec::with_capacity(assets.len());
    let mut code = Vec::new();
    for ((name, cooked, shader_code), id) in assets.into_iter().zip(ids) {
        let version = builder.add(id, &cooked, STORAGE)?;
        if let Some((shader_code, whole)) = shader_code {
            code.push((name.clone(), shader_code, whole));
        }
        published.push(Published { name, id, version });
    }
    let bytes = builder.finish()?;
    let (code_dir, cooked_dir) =
        shaders.map_or((None, None), |shaders| (shaders.code, shaders.cooked));
    for (name, shader_code, whole) in code {
        let written = [(code_dir, Some(shader_code)), (cooked_dir, whole)];
        for (directory, bytes) in written {
            let (Some(directory), Some(bytes)) = (directory, bytes) else { continue };
            let file = directory.join(&name);
            let parent = file.parent().expect("a file below the directory");
            io.create_dir_all(parent).await.map_err(at(parent.display()))?;
            io.replace(&file, bytes).await.map_err(|failed| at(file.display())(failed.error))?;
        }
    }
    if let Some(directory) = pack.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        io.create_dir_all(directory).await.map_err(at(directory.display()))?;
    }
    io.replace(pack, bytes).await.map_err(|failed| at(pack.display())(failed.error))?;
    Ok(published)
}

/// Cooks `sources`, files held in memory, each a path below a sources directory and its
/// bytes, by the code [`cook`] runs on a directory that holds them: the same listing, the
/// same names, the same readers, the same IDs and so the same versions. Returns each asset
/// [`cook`] would write, what it would publish and its cooked bytes, in byte order of the
/// names; writes nothing and reads no file.
///
/// A path is `/`-separated names, none empty, `.` or `..` and none holding a backslash, and
/// no path is the directory of another: what a directory's listing can give. The future
/// [`cook`] runs is polled once here, on the calling thread, and never waits. Fails as
/// [`cook`] fails for the same files, but for the pack's refusals, since this entry builds no
/// pack: `PackBuilder::add`'s, among them a cooked asset over `lactose_io::MAX_READ_BYTES`
/// (1 GiB), and `PackBuilder::finish`'s. Fails also with: `InvalidData` for a path that breaks
/// the rule above; `Unsupported` for a shader source, which this entry does not cook; and
/// `NotFound` if `sources` holds no `.gltf` file.
pub fn cook_in_memory(
    sources: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<(Published, CookedAsset)>> {
    let cooked = pin!(cook_held(sources));
    // Over memory, `list` awaits nothing, and `gltf_assets` and `mesh_source` await nothing
    // but `Sources::read`, directly or through `read_listed`: a read of memory is ready at
    // once, so one poll ends the cook.
    match cooked.poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(cooked) => cooked,
        Poll::Pending => unreachable!("a read of memory never waits"),
    }
}

/// [`cook_in_memory`]'s cook, a future that is ready at its first poll.
async fn cook_held(sources: &BTreeMap<String, Vec<u8>>) -> Result<Vec<(Published, CookedAsset)>> {
    let read = Sources::Memory(sources);
    let listed = list(read).await?;
    if let Some(shader) = listed.shaders.first() {
        return Err(Error::new(
            ErrorKind::Unsupported,
            format!(
                "{}: a shader source, which a cook of sources in memory does not cook",
                shader.path
            ),
        ));
    }
    if listed.gltf.is_empty() && listed.scene.is_none() {
        return Err(Error::new(
            ErrorKind::NotFound,
            format!("no `{SOURCE}` or `{SCENE}` file among the sources"),
        ));
    }
    let mut assets = gltf_assets(read, &listed).await?;
    assets.extend(scene_assets(read, &listed, &assets).await?);
    assets.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let ids = identify(assets.iter().map(|(name, cooked)| (name.as_str(), cooked)))?;
    let cooked = assets
        .into_iter()
        .zip(ids)
        .map(|((name, cooked), id)| (Published { name, id, version: cooked.version() }, cooked));
    Ok(cooked.collect())
}

/// Where a cook reads its sources.
#[derive(Clone, Copy)]
enum Sources<'a> {
    /// The directory `root`, each file read through `io` when the cook reaches it.
    Directory { io: &'a Io, root: &'a Path },
    /// Each file's path below the sources and its bytes.
    Memory(&'a BTreeMap<String, Vec<u8>>),
}

impl Sources<'_> {
    /// The bytes of the listed file `path`, below the sources.
    async fn read(self, path: &str) -> Result<Vec<u8>> {
        match self {
            Self::Directory { io, root } => io.read_file(root.join(path)).await.map_err(at(path)),
            Self::Memory(files) => Ok(files.get(path).expect("a listed file").clone()),
        }
    }
}

/// The assets of every `.gltf` source of `listed`, each a name and the cooked asset, in no
/// stated order: a skeleton, or a mesh, its materials and their textures, or both
/// (`README.md`, "Several kinds from one source"). Each texture is cooked once, by name,
/// however many materials of however many sources use it.
async fn gltf_assets(read: Sources<'_>, listed: &Listed) -> Result<Vec<(String, CookedAsset)>> {
    let mut assets = Vec::new();
    let mut textures: BTreeMap<String, TextureRequest> = BTreeMap::new();
    for path in &listed.gltf {
        let bytes = read.read(path).await?;
        // A source that names no mesh is read as it was before the mesh kind.
        if !Geometry::names_a_mesh(&bytes).map_err(at(path))? {
            let cooked = SkeletonProcessor.process(&bytes).map_err(at(path))?;
            let name = format!("{}{SKELETON}", path.strip_suffix(SOURCE).expect("a source"));
            fits(&name, &cooked).map_err(at(path))?;
            assets.push((name, cooked));
            continue;
        }
        let source = mesh_source(read, &listed.files, path, &bytes).await.map_err(at(path))?;
        for (name, cooked) in &source.assets {
            fits(name, cooked).map_err(at(path))?;
        }
        assets.extend(source.assets);
        textures.extend(source.textures.into_iter().map(|request| (request.name(), request)));
    }
    for (name, request) in textures {
        let bytes =
            read_listed(read, &listed.files, &request.image).await.map_err(at(&request.image))?;
        let texture = texture::texture(&bytes, request.format).map_err(at(&request.image))?;
        let cooked = checked(TextureLoader, &texture, texture.encode(), [])?;
        fits(&name, &cooked).map_err(at(&request.image))?;
        assets.push((name, cooked));
    }
    Ok(assets)
}

/// The assets of the scene source of `listed`, if it holds one: its regions' parts and
/// baselines and the region layout (`README.md`, "The step from a scene source to its
/// regions"), the meshes it names found among `assets`, the assets of the glTF sources. The
/// heights file its `terrain` key names is read through [`read_listed`] and checked once for
/// the scene (`region::heights`) before any region cooks.
async fn scene_assets(
    read: Sources<'_>,
    listed: &Listed,
    assets: &[(String, CookedAsset)],
) -> Result<Vec<(String, CookedAsset)>> {
    let Some(path) = &listed.scene else { return Ok(Vec::new()) };
    let bytes = read.read(path).await?;
    let scene = Scene::parse(&bytes).map_err(at(path))?;
    let mut meshes = BTreeMap::new();
    for (name, cooked) in assets {
        if cooked.header.kind() != Mesh::KIND {
            continue;
        }
        let mesh = Mesh::decode(&cooked.bytes).map_err(at(name))?;
        let stem = name.strip_suffix(MESH).expect("a mesh's name ends in its kind's ending");
        let cooked = CookedMesh {
            id: AssetId::from_name(name),
            skinned: mesh.bones != 0,
            export: collision_export(&mesh),
        };
        meshes.insert(format!("{stem}{SOURCE}"), cooked);
    }
    let heights = match &scene.heights {
        Some(file) => {
            let bytes = read_listed(read, &listed.files, file).await.map_err(region::terrain);
            let heights = bytes.and_then(|bytes| region::heights(&scene, file, &bytes));
            Some(heights.map_err(at(path))?)
        }
        None => None,
    };
    let cooked = region::cook(&scene, &meshes, heights.as_ref()).map_err(at(path))?;
    for (name, cooked) in &cooked {
        fits(name, cooked).map_err(at(path))?;
    }
    Ok(cooked)
}

/// Refuses `cooked`, the asset `name`, if it is of more cooked bytes than a store under
/// `IoBudget::STREAMED` has in flight: that store refuses each load of it. The bytes are the
/// ones the store counts, a version's size, whatever length the pack compresses them to.
fn fits(name: &str, cooked: &CookedAsset) -> Result<()> {
    let window = IoBudget::STREAMED.in_flight_bytes;
    let size = cooked.bytes.len() as u64;
    if size > window {
        return Err(invalid(format!(
            "`{name}` is {size} cooked bytes, where a store has at most {window} in flight and \
             so loads no larger asset"
        )));
    }
    Ok(())
}

/// The assets of a source that names a mesh, and the textures its materials use.
struct MeshSource {
    assets: Vec<(String, CookedAsset)>,
    textures: Vec<TextureRequest>,
}

/// The assets of the source at `path` below the sources, `bytes`, which names a mesh: its
/// skeleton if a node is marked (`README.md`, "Several kinds from one source"), its mesh and
/// its mesh's materials, each loaded back through its loader before it is returned; and
/// the textures the materials use, which the caller cooks once for the whole cook.
async fn mesh_source(
    read: Sources<'_>,
    files: &BTreeSet<String>,
    path: &str,
    bytes: &[u8],
) -> Result<MeshSource> {
    let stem = path.strip_suffix(SOURCE).expect("a source");
    let document = Document::parse(bytes)?;
    let geometry = Geometry::parse(bytes)?;
    let mut assets = Vec::new();
    // A mark on a node, a bone's or a socket's, or one the skeleton's reading refuses.
    let marked = document
        .nodes
        .iter()
        .any(|node| node.extras.mark.is_some() || node.extras.repeated.is_some());
    if marked {
        assets.push((format!("{stem}{SKELETON}"), SkeletonProcessor.process(bytes)?));
    }
    let mut buffers = Vec::with_capacity(geometry.buffers.len());
    for (index, buffer) in geometry.buffers.iter().enumerate() {
        let at = at(format!("buffer {index}"));
        let Some(uri) = &buffer.uri else {
            return Err(at(Error::new(
                ErrorKind::Unsupported,
                "no `uri`, as a binary glTF's buffer has none: write the buffer as a file \
                 beside the source",
            )));
        };
        let read = async {
            let file = geometry::resolve(path, uri)?;
            let mut bytes = read_listed(read, files, &file).await?;
            if bytes.len() < buffer.byte_length {
                return Err(invalid(format!(
                    "`{file}` holds {} bytes, where the buffer's `byteLength` is {}",
                    bytes.len(),
                    buffer.byte_length
                )));
            }
            bytes.truncate(buffer.byte_length);
            Ok(bytes)
        };
        buffers.push(read.await.map_err(at)?);
    }
    let read = mesh::read(&document, &geometry, &buffers, path, stem)?;
    match read.skin {
        None => render_clip::refuse_unskinned(bytes)?,
        Some(index) => {
            let hierarchy = document.hierarchy()?;
            let skin = &geometry.skins[index];
            let (skeleton, joints) = render_skeleton::read(&document, &hierarchy, skin, index)?;
            let name = format!("{stem}{RENDER_SKELETON}");
            let reference = AssetRef::new(AssetId::from_name(&name));
            assets.push((name, checked(RenderSkeletonLoader, &skeleton, skeleton.encode(), [])?));
            let clips =
                render_clip::read(bytes, &document, &geometry, &buffers, &joints, reference)?;
            for (clip_name, clip) in clips {
                let cooked = checked(RenderClipLoader, &clip, clip.encode(), [reference.id()])?;
                assets.push((format!("{stem}.{clip_name}{RENDER_CLIP}"), cooked));
            }
        }
    }
    let mut textures = Vec::new();
    for (name, material) in read.materials {
        let value = material.material;
        let dependencies = value.textures.iter().flatten().map(|texture| texture.texture.id());
        assets.push((name, checked(MaterialLoader, &value, value.encode(), dependencies)?));
        textures.extend(material.textures);
    }
    let dependencies = read.mesh.materials.iter().map(|material| material.id());
    let cooked = checked(MeshLoader, &read.mesh, read.mesh.encode(), dependencies)?;
    assets.push((format!("{stem}{MESH}"), cooked));
    Ok(MeshSource { assets, textures })
}

/// `bytes`, the encoding of `value`, as a cooked asset with `dependencies`, loaded back
/// through `loader` first, so that an asset the runtime would refuse, or read as another
/// value, is never cooked.
pub(crate) fn checked<L: Loader>(
    loader: L,
    value: &L::Asset,
    bytes: Vec<u8>,
    dependencies: impl IntoIterator<Item = AssetId>,
) -> Result<CookedAsset>
where
    L::Asset: PartialEq + core::fmt::Debug,
{
    let cooked = CookedAsset::new::<L::Asset>(bytes, dependencies);
    let loaded = loader.load(&cooked.bytes, cooked.header.dependencies())?;
    assert_eq!(&loaded, value, "the encoder and the loader disagree on the byte form");
    Ok(cooked)
}

/// The bytes of the file `file` below the sources, which a source's URI names: refused
/// (`NotFound`) unless the listing of the sources holds a file of exactly that path, so a
/// URI that names a file in another case is refused on every host, as it would be on a
/// file system that tells cases apart.
async fn read_listed(read: Sources<'_>, files: &BTreeSet<String>, file: &str) -> Result<Vec<u8>> {
    if !files.contains(file) {
        return Err(Error::new(
            ErrorKind::NotFound,
            format!(
                "`{file}` is not a file below the sources: a URI names a file in its exact case"
            ),
        ));
    }
    read.read(file).await
}

/// The ID of each of `assets`, named and cooked, in order: each name claimed once
/// ([`claim`]), and the assets refused where their dependencies form a cycle ([`acyclic`]).
fn identify<'a>(assets: impl Iterator<Item = (&'a str, &'a CookedAsset)>) -> Result<Vec<AssetId>> {
    let assets: Vec<(&str, &CookedAsset)> = assets.collect();
    let mut claimed = BTreeMap::new();
    let mut ids = Vec::with_capacity(assets.len());
    for (name, _) in &assets {
        ids.push(claim(&mut claimed, name)?);
    }
    let graph = assets
        .iter()
        .zip(&ids)
        .map(|(&(name, cooked), &id)| (id, (name, cooked.header.dependencies())));
    acyclic(&graph.collect())?;
    Ok(ids)
}

/// Refuses assets whose dependencies form a cycle, naming each asset of the first cycle
/// found from the asset of lowest ID. `graph` holds each asset's name and the IDs it
/// depends on; a dependency the graph does not hold, an asset of another pack, is not
/// followed.
fn acyclic(graph: &BTreeMap<AssetId, (&str, &[AssetId])>) -> Result<()> {
    #[derive(Clone, Copy, PartialEq)]
    enum Visit {
        Open,
        Done,
    }
    let mut visits: BTreeMap<AssetId, Visit> = BTreeMap::new();
    for &start in graph.keys() {
        if visits.contains_key(&start) {
            continue;
        }
        // The path from `start`, each asset with the index of its next dependency.
        let mut path: Vec<(AssetId, usize)> = vec![(start, 0)];
        visits.insert(start, Visit::Open);
        while let Some((id, next)) = path.last_mut() {
            let Some(&dependency) = graph[id].1.get(*next) else {
                visits.insert(*id, Visit::Done);
                path.pop();
                continue;
            };
            *next += 1;
            if !graph.contains_key(&dependency) {
                continue;
            }
            match visits.get(&dependency) {
                Some(Visit::Done) => {}
                Some(Visit::Open) => {
                    let first = path.iter().position(|(id, _)| *id == dependency);
                    let names = path[first.expect("an open asset is on the path")..]
                        .iter()
                        .map(|(id, _)| graph[id].0)
                        .chain([graph[&dependency].0]);
                    return Err(Error::new(
                        ErrorKind::InvalidData,
                        format!(
                            "{}: its dependencies form a cycle: {}",
                            graph[&dependency].0,
                            names.collect::<Vec<_>>().join(" -> ")
                        ),
                    ));
                }
                None => {
                    visits.insert(dependency, Visit::Open);
                    path.push((dependency, 0));
                }
            }
        }
    }
    Ok(())
}

/// The sources a cook reads, each list in byte order of the paths below `sources`.
struct Listed {
    /// Each `.gltf` file.
    gltf: Vec<String>,
    /// The one `.scene` file, if there is one.
    scene: Option<String>,
    /// Each shader source and its link module.
    shaders: Vec<Source>,
    /// Every file, of every ending: what a source's URI may name.
    files: BTreeSet<String>,
}

/// The sources `read` holds, their paths `/`-separated, in byte order: the order the cook
/// reads them in, whatever order the platform lists a directory in.
async fn list(read: Sources<'_>) -> Result<Listed> {
    let mut gltf = Vec::new();
    let mut slang = Vec::new();
    let mut scenes = Vec::new();
    let mut files = BTreeSet::new();
    match read {
        Sources::Directory { io, root } => {
            let mut directories = vec![String::new()];
            while let Some(directory) = directories.pop() {
                let listed = root.join(&directory);
                for entry in io.read_dir(&listed).await.map_err(at(listed.display()))? {
                    let Some(name) = entry.name.to_str() else {
                        return Err(Error::new(
                            ErrorKind::InvalidData,
                            format!(
                                "{directory}{}: a name that is not UTF-8",
                                entry.name.display()
                            ),
                        ));
                    };
                    let path = format!("{directory}{name}");
                    match entry.kind {
                        EntryKind::Directory => directories.push(format!("{path}/")),
                        EntryKind::File => {
                            file(name, &path, [&mut gltf, &mut slang, &mut scenes])?;
                            files.insert(path);
                        }
                        EntryKind::Other => {
                            return Err(Error::new(
                                ErrorKind::Unsupported,
                                format!("{path}: neither a file nor a directory"),
                            ));
                        }
                    }
                }
            }
        }
        Sources::Memory(held) => {
            for path in held.keys() {
                let components: Vec<&str> = path.split('/').collect();
                let broken = components
                    .iter()
                    .any(|name| matches!(*name, "" | "." | "..") || name.contains('\\'));
                // The paths are in byte order, so the first at or after `path/` is below it if
                // any is. Not the key after `path`: `-` sorts before `/`, so `path-x` can stand
                // between them.
                let below = format!("{path}/");
                let next = held.range::<str, _>((Included(below.as_str()), Unbounded)).next();
                if broken || next.is_some_and(|(next, _)| next.starts_with(&below)) {
                    return Err(Error::new(
                        ErrorKind::InvalidData,
                        format!(
                            "{path}: not a file's path a directory could hold, `/`-separated \
                             names, none empty, `.` or `..` and none holding `\\`"
                        ),
                    ));
                }
                let name = components.last().expect("a path has a component");
                file(name, path, [&mut gltf, &mut slang, &mut scenes])?;
                files.insert(path.clone());
            }
        }
    }
    gltf.sort_unstable();
    scenes.sort_unstable();
    if let [first, second, ..] = &scenes[..] {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("{second}: a second scene source beside {first}, where a cook reads one"),
        ));
    }
    let (links, shaders): (Vec<String>, Vec<String>) =
        slang.into_iter().partition(|path| path.ends_with(LINK));
    for link in &links {
        let shader = format!("{}{SLANG}", link.strip_suffix(LINK).expect("a link module"));
        if !shaders.contains(&shader) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("{link}: a link module, and there is no shader `{shader}` beside it"),
            ));
        }
    }
    let mut shaders: Vec<Source> = shaders
        .into_iter()
        .map(|path| {
            let link = format!("{}{LINK}", path.strip_suffix(SLANG).expect("a shader"));
            Source { link: links.contains(&link).then_some(link), path }
        })
        .collect();
    shaders.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(Listed { gltf, scene: scenes.pop(), shaders, files })
}

/// The listing's rule for the file `name` at `path`: a `.gltf` source is pushed to `gltf`,
/// a Slang source outside the imported modules to `slang` and a scene source to `scenes`; a
/// name that is only an ending or whose ending is not in lowercase, and a binary glTF, are
/// refused.
fn file(name: &str, path: &str, [gltf, slang, scenes]: [&mut Vec<String>; 3]) -> Result<()> {
    if only_an_ending(name) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!(
                "{path}: a name that is only an ending, which would cook to an asset whose file \
                 name is empty: give it a name before the ending"
            ),
        ));
    }
    if let Some(renamed) = lowercase_ending(name) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!(
                "{path}: an ending the cooker reads in lowercase alone, so that an asset's name \
                 is the same on every file system: rename it `{renamed}`"
            ),
        ));
    }
    if name.ends_with(SOURCE) {
        gltf.push(path.to_owned());
    } else if name.ends_with(BINARY) {
        return Err(Error::new(
            ErrorKind::Unsupported,
            format!("{path}: a binary glTF, where the cooker reads `{SOURCE}`"),
        ));
    } else if name.ends_with(SLANG) && !path.starts_with(MODULES) {
        slang.push(path.to_owned());
    } else if name.ends_with(SCENE) {
        scenes.push(path.to_owned());
    }
    Ok(())
}

/// Whether `name` is `.gltf`, `.glb`, `.slang` or `.scene` alone, in any case.
fn only_an_ending(name: &str) -> bool {
    [SOURCE, BINARY, SLANG, SCENE].iter().any(|ending| name.eq_ignore_ascii_case(ending))
}

/// `name` with its ending in lowercase, if it ends in `.gltf`, `.glb`, `.slang` or `.scene`
/// written in another case (`.GLTF`, `.Glb`, `.Slang`, `.Scene`).
fn lowercase_ending(name: &str) -> Option<String> {
    let (stem, ending) = name.rsplit_once('.')?;
    let lower = ending.to_ascii_lowercase();
    (lower != ending && [SOURCE, BINARY, SLANG, SCENE].contains(&format!(".{lower}").as_str()))
        .then(|| format!("{stem}.{lower}"))
}

/// The error of a request or a processor on `what`, a path, prefixed by it: the pool's
/// errors name no path.
fn at(what: impl core::fmt::Display) -> impl FnOnce(Error) -> Error {
    move |error| Error::new(error.kind(), format!("{what}: {}", error.message()))
}

/// The ID of `name`, claimed for it in `claimed`: refused if another name of the cook has
/// that ID, or if it is `AssetId::NONE`, which names no asset.
fn claim(claimed: &mut BTreeMap<AssetId, String>, name: &str) -> Result<AssetId> {
    let id = AssetId::from_name(name);
    if id.is_none() {
        return Err(Error::new(ErrorKind::InvalidData, format!("{name}: its ID is the empty ID")));
    }
    if let Some(other) = claimed.insert(id, name.to_owned()) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("{name}: its ID {:#018x} is also {other}'s", id.to_bits()),
        ));
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An asset of the window's cooked bytes is written, and one of a byte more is refused
    /// naming the asset and both figures.
    #[test]
    fn an_asset_of_the_window_fits_and_one_a_byte_over_does_not() {
        let window = usize::try_from(IoBudget::STREAMED.in_flight_bytes).unwrap();
        let asset = |size| CookedAsset::new::<lactose_renderer::Texture>(vec![0; size], []);
        fits("sky.srgb.texture", &asset(window)).unwrap();
        let error = fits("sky.srgb.texture", &asset(window + 1)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        let says = format!(
            "`sky.srgb.texture` is {} cooked bytes, where a store has at most {window} in flight",
            window + 1
        );
        assert!(error.message().starts_with(&says), "{error}");
    }

    #[test]
    fn a_name_is_claimed_once() {
        let mut claimed = BTreeMap::new();
        let id = claim(&mut claimed, "a.skeleton").unwrap();
        assert_eq!(id, AssetId::from_name("a.skeleton"));
        assert_eq!(claim(&mut claimed, "b.skeleton").unwrap(), AssetId::from_name("b.skeleton"));
        let error = claim(&mut claimed, "a.skeleton").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(error.message().contains("also a.skeleton's"), "{error}");
    }

    /// A cycle is refused, naming its assets in order; a chain, a diamond and a dependency
    /// outside the pack are not.
    #[test]
    fn dependencies_that_form_a_cycle_are_refused() {
        let [a, b, c, d, outside] = ["a", "b", "c", "d", "outside"].map(AssetId::from_name);
        let check = |edges: &[(&str, AssetId, &[AssetId])]| {
            let graph = edges.iter().map(|&(name, id, dependencies)| (id, (name, dependencies)));
            acyclic(&graph.collect())
        };
        let diamond = [("a", a, &[b, c][..]), ("b", b, &[d]), ("c", c, &[d]), ("d", d, &[outside])];
        check(&diamond).unwrap();
        let cycles: [&[(&str, AssetId, &[AssetId])]; 3] = [
            &[("a", a, &[b]), ("b", b, &[a])],
            &[("a", a, &[b]), ("b", b, &[c]), ("c", c, &[a])],
            &[("a", a, &[a])],
        ];
        for edges in cycles {
            let error = check(edges).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidData);
            assert!(error.message().contains("form a cycle"), "{error}");
        }
        let error = check(&[("a", a, &[b]), ("b", b, &[c]), ("c", c, &[b])]).unwrap_err();
        assert!(error.message().ends_with(": b -> c -> b"), "{error}");
    }

    /// What the cook runs on its assets before the pack: their IDs by name, and the cycle
    /// check over the dependencies their headers hold.
    #[test]
    fn the_cook_identifies_its_assets_and_refuses_a_cycle_among_them() {
        let asset = |dependencies: &[&str]| {
            let dependencies = dependencies.iter().map(|name| AssetId::from_name(name));
            CookedAsset::new::<lactose_renderer::Texture>(Vec::new(), dependencies)
        };
        let chain = [("a.mesh", asset(&["a.material"])), ("a.material", asset(&["outside"]))];
        let ids = identify(chain.iter().map(|(name, cooked)| (*name, cooked))).unwrap();
        assert_eq!(ids, [AssetId::from_name("a.mesh"), AssetId::from_name("a.material")]);
        let cycle = [("a.mesh", asset(&["a.material"])), ("a.material", asset(&["a.mesh"]))];
        let error = identify(cycle.iter().map(|(name, cooked)| (*name, cooked))).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(error.message().contains("its dependencies form a cycle"), "{error}");
    }
}
