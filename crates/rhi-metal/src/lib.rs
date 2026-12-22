//! The native Metal backend of `lactose-rhi-api`, with no window: a device made against the
//! contract's required set on an Apple GPU of the Metal 3 family with tier 2 argument
//! buffers, reporting what it offers of the optional set. On every other target the crate
//! is empty.
//!
//! [`MetalDevice::new`] makes a device. It checks every rule of the contract's "Every
//! backend" column before the driver call the rule guards, so a breach is refused as a
//! value and never reaches the driver; the rules null alone checks are the caller's to
//! keep, and Metal API validation and shader validation report a breach of them.
//!
//! What a device counts as pending is completion: a submit's last command buffer waits for
//! the queue's own shared event to reach the stamp before its own, then signals it to its
//! stamp, so the event reaches a stamp once that submit and every submit before it on the
//! queue have ended; the device reads it before each check (`lactose-rhi-api`'s README,
//! "Queues by role", and `submit.rs`).

#![cfg_attr(not(target_os = "macos"), forbid(unsafe_code))]

#[cfg(target_os = "macos")]
mod archive;
#[cfg(target_os = "macos")]
mod convert;
#[cfg(target_os = "macos")]
mod device;
#[cfg(target_os = "macos")]
mod encoder;
#[cfg(target_os = "macos")]
mod heap;
#[cfg(target_os = "macos")]
mod pipeline;
#[cfg(target_os = "macos")]
mod raw;
#[cfg(target_os = "macos")]
mod submit;
#[cfg(target_os = "macos")]
mod surface;
#[cfg(target_os = "macos")]
mod swapchain;

// The state with no driver in it, compiled for tests on every target, so that the nightly
// Miri job, on Linux, runs their unit tests (`SAFETY.md`, "What Miri covers"). Off macOS only
// those tests use them.
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "used by the macOS device alone"))]
mod cache;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "used by the macOS device alone"))]
mod display;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "used by the macOS device alone"))]
mod holders;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "used by the macOS device alone"))]
mod records;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "used by the macOS device alone"))]
mod table;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "used by the macOS device alone"))]
mod timing;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "used by the macOS device alone"))]
mod wait;

#[cfg(target_os = "macos")]
pub use device::MetalDevice;

/// Takes a lock, through a poisoning: a test that fails while a lock is held reports its
/// own failure, not a panic in every call after it.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
