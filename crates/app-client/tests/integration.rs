//! `lactose-app-client`'s test target (D150): each file beside this one is a module of it, named
//! after the file, but `memory.rs`, a target of its own. `protocol`, the runner's module, and
//! `shared`, what this target shares with `lactose-renderer`'s, are declared once here.

#![forbid(unsafe_code)]

#[path = "../../../tools/xtask/src/harness/protocol.rs"]
#[expect(
    clippy::wrong_self_convention,
    reason = "the runner's module as written; it is included, not owned, here"
)]
#[allow(
    unfulfilled_lint_expectations,
    reason = "the boundary lints these expectations name are not configured outside the boundary"
)]
#[allow(dead_code, reason = "the runner's module as written; a test uses what it needs")]
mod protocol;

#[path = "../../renderer/tests/shared/mod.rs"]
mod shared;

mod boom;
mod capacities;
mod extract;
mod gpu;
mod io_pool;
mod null;
mod packs;
mod present;
mod recorded;
mod recovery;
mod scene_turns;
mod stall;
mod streaming;
mod support;
mod timing;
mod upload;
mod walk;
