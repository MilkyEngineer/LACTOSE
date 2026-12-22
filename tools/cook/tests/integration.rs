//! The integration tests of `lactose-cook` as one test binary (D150): each file beside this one is
//! a module of it, named after the file. `common`, the support they share, is declared once here.

#![forbid(unsafe_code)]

mod common;

mod collision;
mod memory;
mod mesh;
mod refusals;
mod region;
mod render;
mod shader;
mod skeleton;
mod terrain;
mod texture;
