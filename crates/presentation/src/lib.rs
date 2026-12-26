//! The presentation schedule (architecture sections 5.3 and 13): what runs once a render
//! frame on a world's presentation snapshot. It interpolates between the snapshot pair, places
//! the camera rig's pivot and boom, samples every remote entity of a client's replicated world
//! from the interpolation buffer in one batch call and writes the placements through the
//! renderer's ring, and hands the frame's presentation events to a sink, each once. It poses
//! each character from its render clips as a palette of bone transforms, and owns the two
//! render kinds the pose reads, the render skeleton and the render clip.
//!
//! Backend tier, outside the determinism boundary and no carrier of its lint file: the crate
//! declares nothing a world registers, no system, component, resource or applier, so its
//! floats and its state reach no simulation (`docs/plans/milestone-2.md`, decision 5.18). The
//! `README.md` is the contract.
//!
//! # Where to start
//!
//! - [`Presentation`] runs the schedule of one shown world with [`Presentation::frame`], on
//!   the pair the frame acquired, given a [`PresentView`]; [`ScheduleOutput`] is the camera it
//!   placed, and [`Presentation::remote`] lends the remote rows it sampled.
//! - [`interpolate`] is the transform a frame shows a presented row at.
//! - [`CameraPose`] is the pivot and boom a frame's camera is latched with; [`Orbit`] is the
//!   rig's direction from the newest raw sample.
//! - [`BoomCollision`] keeps the collision meshes a boom is held to and answers it:
//!   [`Presentation::frame`] asks it through a [`BoomView`], the caller again at the latch.
//! - [`EventSink`] is where the frame's events go; [`upload`] writes the remote rows from the
//!   frame's job.
//! - [`Poses::pose`] poses a frame's characters from a [`RenderRigs`] table, and
//!   [`Poses::hand_over`] gives each palette to the caller's closure; [`RenderSkeleton`] and
//!   [`RenderClip`] are the kinds it reads, each with its loader.
//! - [`Presentation::phases`] lends the phase of each remote sample, and [`RemotePhases`]
//!   carries them to the pose of a client's replicated world.
//!
//! # Nothing of it is read by the simulation
//!
//! Neither render kind is a `SimulationAsset`, so no region's pinned table hands one to the
//! boundary's code (`README.md`, "Proof"):
//!
//! ```compile_fail
//! use lactose_asset_api::{AssetRef, PinnedTable};
//! use lactose_presentation::RenderSkeleton;
//!
//! fn read(table: &PinnedTable, skeleton: AssetRef<RenderSkeleton>) {
//!     let _ = table.get(skeleton);
//! }
//! ```
//!
//! ```compile_fail
//! use lactose_asset_api::{AssetRef, PinnedTable};
//! use lactose_presentation::RenderClip;
//!
//! fn read(table: &PinnedTable, clip: AssetRef<RenderClip>) {
//!     let _ = table.get(clip);
//! }
//! ```

#![forbid(unsafe_code)]

mod boom;
mod bytes;
mod camera;
mod clip;
mod pose;
mod remote;
mod schedule;
mod skeleton;

pub use boom::{BoomCollision, BoomView};
pub use camera::{CameraPose, Orbit, interpolate};
pub use clip::{RenderClip, RenderClipLoader};
pub use pose::{HandOver, PoseCounts, Poses, RemotePhases, RenderRig, RenderRigs};
pub use remote::{RemotePhase, upload};
pub use schedule::{EventSink, PresentView, Presentation, RemoteView, ScheduleOutput};
pub use skeleton::{JointPose, RenderJoint, RenderSkeleton, RenderSkeletonLoader};

// The schedule moves between the frame's jobs with what it holds.
const _: () = {
    const fn send<T: Send + 'static>() {}
    const fn plain<T: Copy + Send + Sync + 'static>() {}
    const fn shared<T: Send + Sync + 'static>() {}
    send::<Presentation>();
    send::<Poses>();
    shared::<RenderRigs>();
    shared::<BoomCollision>();
    plain::<CameraPose>();
    plain::<Orbit>();
    plain::<ScheduleOutput>();
    plain::<BoomView<'static>>();
    plain::<RemotePhases<'static>>();
};
