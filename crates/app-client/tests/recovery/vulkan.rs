//! Row 237's client half on `VulkanDevice::headless` (`VK_EXT_headless_surface`): a present
//! answered `Stale` or refused. The Vulkan step of `cargo xtask gpu` runs it under each driver,
//! by the prefix `recovery::vulkan::`, with the shaders it cooked; a driver that offers no
//! headless surface skips it, said so. Nothing here loses a Vulkan device: the watchdog's
//! recovery is Metal's (`metal`), and Vulkan's suite loses none.

use std::sync::Arc;

use lactose_app_client::Backend;
use lactose_core::{ErrorKind, Result};
use lactose_rhi_api::{DeviceRequest, HEAP_SLOTS_DEFAULT, MessageSink, SAMPLERS_DEFAULT};
use lactose_rhi_vulkan::VulkanDevice;

use super::{Device, a_stale_present_resizes_and_a_refused_one_is_skipped, on_device};
use crate::support::Said;

fn open(request: DeviceRequest) -> Result<Arc<dyn Device>> {
    Ok(Arc::new(VulkanDevice::headless(request)?))
}

/// Whether the driver offers a headless surface: a device made and let go, which said nothing.
fn headless() -> bool {
    let said = Arc::new(Said::default());
    let request = DeviceRequest {
        adapter: std::env::var("LACTOSE_GPU_ADAPTER").ok(),
        surface: None,
        heap_slots: HEAP_SLOTS_DEFAULT,
        samplers: SAMPLERS_DEFAULT,
        pipeline_cache: Vec::new(),
        messages: Arc::clone(&said) as Arc<dyn MessageSink>,
    };
    match VulkanDevice::headless(request) {
        Ok(device) => drop(device),
        Err(error) if error.kind() == ErrorKind::Unsupported => {
            println!(
                "a_stale_present_resizes_and_a_refused_one_is_skipped_on_vulkan: skipped, {error}"
            );
            return false;
        }
        Err(error) => panic!("a headless device: {error}"),
    }
    let texts = crate::support::lock(&said.texts);
    assert!(texts.is_empty(), "the probe's device said {texts:?}");
    true
}

/// Row 237's client half on Vulkan ([`a_stale_present_resizes_and_a_refused_one_is_skipped`]).
#[test]
#[ignore = "needs a Vulkan device: cargo xtask gpu"]
fn a_stale_present_resizes_and_a_refused_one_is_skipped_on_vulkan() {
    if headless() {
        let run = on_device(Backend::Vulkan, None, open, |_, swapchain| swapchain);
        a_stale_present_resizes_and_a_refused_one_is_skipped(run, "Vulkan");
    }
}
