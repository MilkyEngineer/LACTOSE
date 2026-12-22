//! The client binary's two fixed-frame runs over cooked packs, criteria 1(c) and 5(b) of the
//! milestone 3 plan: the scenes they mount, their arguments and what each passes by. `gpu
//! --client` makes both beside its device tests, and `measure scene-frame` makes both and
//! writes their files, so each judgment is here once.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::measure::{self, Chosen, ClientBackend};
use crate::{scene, vulkan};

/// The client binary, and its package.
pub const CLIENT: &str = "lactose-app-client";

/// What a run of the client binary is judged to be: its verdict, the line its report shows, and
/// the run as the report records it.
pub type Judged = (vulkan::Verdict, String, vulkan::Ended);

/// A fixed-frame run over the packs of a scene of `tools/scene-gen`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixedRun {
    /// Over `reduced`, whose last frame is held to the reference: criterion 1(c).
    Streamed,
    /// The walk (`--walk`) over `walkers`, whose last frame's skinned vertices and lit pixels
    /// are held to the host's: criterion 5(b).
    Walk,
}

impl FixedRun {
    /// Both, in the order they are made.
    pub const ALL: [Self; 2] = [Self::Streamed, Self::Walk];

    /// The scene, by `scene-gen`'s name.
    #[must_use]
    pub const fn scene(self) -> &'static str {
        match self {
            Self::Streamed => "reduced",
            Self::Walk => "walkers",
        }
    }

    /// The ID of the scene's region the client is told to join.
    #[must_use]
    pub const fn region(self) -> &'static str {
        match self {
            Self::Streamed => "12845299639868734099",
            Self::Walk => "17464060706807557751",
        }
    }

    /// How many of the region's the last frame must be held to: the instances `reduced`'s one
    /// region places (`tools/scene-gen/README.md`), or the walkers of the crowd.
    #[must_use]
    pub const fn held(self) -> usize {
        match self {
            Self::Streamed => 64,
            Self::Walk => 256,
        }
    }

    /// The frames it is asked for.
    #[must_use]
    pub const fn frames(self) -> &'static str {
        match self {
            Self::Streamed => measure::TRIANGLE_FRAMES,
            Self::Walk => measure::WALK_FRAMES,
        }
    }

    /// Its own name in those of the files it writes.
    #[must_use]
    pub const fn file(self) -> &'static str {
        match self {
            Self::Streamed => "streamed",
            Self::Walk => "walk",
        }
    }

    /// The directory of packs it mounts, of the runs' directory `dir`.
    #[must_use]
    pub fn packs(self, dir: &Path) -> PathBuf {
        match self {
            Self::Streamed => dir.join("packs"),
            Self::Walk => dir.join("walk").join("packs"),
        }
    }

    /// The directory its scene's sources are written in, of the runs' directory `dir`.
    fn sources(self, dir: &Path) -> PathBuf {
        match self {
            Self::Streamed => dir.join("sources"),
            Self::Walk => dir.join("walk").join("sources"),
        }
    }

    /// Its arguments on `backend`'s device named `adapter`, where one is, with the shaders in
    /// the first of `dirs` and in the second, the runs' own, the packs [`cook_scenes`] made and
    /// its pipeline cache and dump, named from `under`.
    #[must_use]
    pub fn args(
        self,
        backend: ClientBackend,
        adapter: Option<&str>,
        [shaders, dir]: [&Path; 2],
        under: &str,
    ) -> Vec<String> {
        let own = |end: &str| dir.join(format!("{under}-{}.{end}", self.file()));
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let mut args = measure::client_args(shaders, &own("cache"), backend, adapter);
        args.extend(["--packs".to_owned(), text(self.packs(dir))]);
        args.extend(["--region", self.region()].map(str::to_owned));
        if self == Self::Walk {
            args.push("--walk".to_owned());
        }
        args.extend(["--fixed".to_owned(), self.frames().to_owned(), text(own("dump"))]);
        args
    }

    /// Judges the run that `ended`, on the device `chosen` where `--adapter` chose one, `metal`
    /// where Metal's validation was on. It passes by decision 5.10's rule, the binary exiting 1
    /// on any validator's message and on any pixel or vertex past its bound, and on its
    /// `Outcome` line: over `reduced` where it mounted a pack and ran the frames asked for after
    /// the region had loaded, with a pixel surely of each instance
    /// ([`measure::streamed_failures`]); over the walk where it mounted both packs and its last
    /// frame was held to the whole crowd ([`measure::walk_failures`]). A run on another adapter
    /// is recorded without its figures ([`refused`]).
    #[must_use]
    pub fn judge(self, chosen: Option<&Chosen>, ended: &vulkan::Ended, metal: bool) -> Judged {
        if let Some(judged) = refused(chosen, ended, metal) {
            return judged;
        }
        let mut verdict = vulkan::judge_ended(CLIENT, ended, None, metal);
        let failures = match self {
            Self::Streamed => measure::streamed_failures(&ended.text(), self.held()),
            Self::Walk => measure::walk_failures(&ended.text(), self.held()),
        };
        if verdict.failure.is_none() && !failures.is_empty() {
            verdict.failure = Some(failures.join("; "));
        }
        let outcome = ended.stdout.lines().find(|line| line.starts_with("Outcome { "));
        (verdict, outcome.unwrap_or("no outcome").to_owned(), ended.clone())
    }
}

/// The verdict of the run that `ended` on another device than the one `chosen` by `--adapter`,
/// or that names none, recorded with its refusal's lines alone and no figure of it; `None` where
/// no device was chosen or the run was on it.
#[must_use]
pub fn refused(chosen: Option<&Chosen>, ended: &vulkan::Ended, metal: bool) -> Option<Judged> {
    let refusal = measure::adapter_refusal(ended, chosen?)?;
    let kept = refusal.kept(ended);
    let mut verdict = vulkan::judge_ended(CLIENT, &kept, None, metal);
    verdict.failure = Some(refusal.why);
    Some((verdict, "no figure recorded: the run is not the adapter's".to_owned(), kept))
}

/// Writes the sources of each run's scene and cooks them into a pack of its own directory
/// ([`FixedRun::packs`]) under `dir`, each emptied first, the walk's with the pack of the
/// scene's assets no source holds beside it: what the runs mount, on every backend. `cargo`
/// runs the generator and the cook from `root`.
///
/// # Errors
///
/// A directory cannot be made, or the generator or the cook fails.
pub fn cook_scenes(cargo: &str, root: &Path, dir: &Path) -> Result<(), String> {
    for run in FixedRun::ALL {
        let (scene, sources, packs) = (run.scene(), run.sources(dir), run.packs(dir));
        for dir in [&sources, &packs] {
            match fs::remove_dir_all(dir) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    return Err(format!("{}: {e}", dir.display()));
                }
                _ => fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?,
            }
        }
        eprintln!("client: cooking the scene `{scene}`");
        scene::write(cargo, root, scene, &sources)?;
        scene::cook(cargo, root, &sources, &packs.join(format!("{scene}.pack")))?;
        if run == FixedRun::Walk {
            scene::pack(cargo, root, scene, &packs.join(format!("{scene}-sim.pack")))?;
        }
    }
    Ok(())
}
