//! The one integration test binary of `lactose-renderer` (D150): every other file in this
//! directory is a module declared here, so the package links one test executable.

#![forbid(unsafe_code)]

mod camera;
mod common;
mod consumers;
mod cooked;
mod cost;
mod device;
mod features;
mod frames;
mod graph;
mod lit_consumers;
mod lit_values;
mod model;
mod scene_consumers;
mod scene_frames;
mod scene_kinds;
mod scene_records;
mod scene_values;
mod sequences;
mod shared;
mod slots;
mod values;
mod writers;
