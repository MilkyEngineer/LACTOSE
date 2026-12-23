//! The client binary's library (`crates/app/README.md`, "What `lactose-app-client` wires"):
//! the two objects `lactose-app`'s shown frame is handed, [`ClientRender`] over the render
//! graph, the renderer and the presentation schedule, and [`ClientPresent`] over the
//! swapchain; the game it shows; and the run `main` calls, with decision 5.1's fixed-frame
//! mode and its CPU reference. A library, so that criterion 3(c)'s test links what ships.
//!
//! The package declares nothing a world registers (decision 5.18): the scene's component,
//! system and session applier are `game-sim`'s, and the registration values are the ones a
//! game crate may not name.

#![forbid(unsafe_code)]

mod characters;
mod extracted;
mod game;
mod present;
pub mod reference;
mod render;
pub mod rigs;
mod run;
pub mod scene;
mod shaders;
mod stamps;

pub use characters::CharacterStats;
pub use game::{
    Frames, GAME, InMemory, PACKS_GAME, Play, REGION, WALK_GAME, WALK_JOIN, WALK_SCHEDULE,
};
pub use present::{ClientPresent, HEAP};
pub use render::{
    BOOM, BOOM_RADIUS, CharacterPose, ClientRender, CrowdFrame, INSTANCES, LastFrame, PROJECTION,
    RegionLines, SkinCounts, StreamedFrame, TARGET_FORMAT,
};
pub use run::{
    Backend, DeviceMaker, FIXED_EXTENT, FIXED_FRACTION, FIXED_SAMPLE, LOG_TARGET, Lost, Mode,
    Options, Outcome, Packs, PresentBarrier, RECOVERIES, Unrecovered, WALK_EXTENT, Wired,
    client_loaders, recover, run, wire,
};
pub use scene::{ClientScene, SceneTerrain};
pub use shaders::{CookedPair, CookedShaders, PipelineCache, SceneStages};
pub use stamps::install_log;
