//! The integration tests of `lactose-scene-gen` as one test binary (D150): each file beside
//! this one is a module of it, named after the file.

#![forbid(unsafe_code)]

mod block;
mod character;
mod cook;
mod digests;
mod parameters;
mod reduced;
mod region;
mod station;
mod terrain;
mod walkers;
mod wall;
