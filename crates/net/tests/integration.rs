//! The integration tests of `lactose-net` as one test binary (D150): each file beside this
//! one is a module of it, named after the file.

#![forbid(unsafe_code)]
#![allow(
    dead_code,
    unused_variables,
    reason = "facade: the consumer sketches are type-checked and never run until the \
              lanes of milestone 4 build what they call"
)]

mod channel;
mod common;
mod consumers;
mod frames;
mod transports;
mod wire;
