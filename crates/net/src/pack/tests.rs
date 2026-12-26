//! The packer over real worlds and over frames made by hand.
//!
//! `model` is `lactose-net-host`'s replication model, taken in by its path as that crate has
//! it: its game, its receiver, and the client's worlds with the hooks they ship with.
//! `common` is the same `Replication` as far as the scripts see it, with a [`Packer`] where
//! the model has its own, the wire's bytes between the two, and the quantiser in them. The
//! modules taken in after it are `lactose-net-host`'s tests, unchanged, over that one.
//!
//! `hand` is a packer whose frames, answers and peers a test writes by hand. The other
//! modules use it, one for each part of the packer, and so do the server end's tests.
//! `sessions` takes its components and its atlas from there and is a model of its own.
//!
//! Under Miri `hand` alone is compiled, for those: the packer compresses, and zstd is a C
//! library.

#[cfg(not(miri))]
mod common;
#[cfg(not(miri))]
mod cuts;
#[cfg_attr(miri, allow(dead_code, reason = "the server end's tests use a part of it"))]
pub(crate) mod hand;
#[cfg(not(miri))]
mod joins;
#[cfg(not(miri))]
#[path = "../../../net-host/tests/common/mod.rs"]
#[allow(
    unused_imports,
    reason = "its scripts are taken in by `common`, over its own `Replication`"
)]
mod model;
#[cfg(not(miri))]
mod rates;
#[cfg(not(miri))]
mod runs;
#[cfg(not(miri))]
mod sessions;
#[cfg(not(miri))]
mod stream;
#[cfg(not(miri))]
mod unfit;
#[cfg(not(miri))]
mod updates;

#[cfg(not(miri))]
#[path = "../../../net-host/tests/clumps.rs"]
mod clumps;
#[cfg(not(miri))]
#[path = "../../../net-host/tests/departures.rs"]
mod departures;
#[cfg(not(miri))]
#[path = "../../../net-host/tests/readiness.rs"]
mod readiness;
#[cfg(not(miri))]
#[path = "../../../net-host/tests/replication.rs"]
mod replication;
