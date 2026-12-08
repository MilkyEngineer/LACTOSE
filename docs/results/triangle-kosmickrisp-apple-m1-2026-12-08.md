# triangle under kosmickrisp, apple-m1, 2026-12-08

Milestone 2's criterion 1: the client binary's fixed-frame run of 600 frames and seven instances under every validator the host's pinned layer has, the last frame's offscreen target read back and held to the CPU reference, and each validator's canary in a process of its own beside it. Threshold: no pixel outside decision 5.1's margin wrong, each canary heard, no other message and nothing at warn or above (milestone 2 plan, section 4, criterion 1; decision 5.10).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Topology | 4 performance + 4 efficiency cores, as the executor detected them |
| Workers | 4 frame workers, the default executor's |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure --all`, which ran `target/release/lactose-app-client --shaders target/measure/shaders/shaders --cache target/measure/triangle/kosmickrisp/pipeline-cache.bin --fixed 600 target/measure/triangle/kosmickrisp/dump` |
| Load average | 3.37 6.05 5.10 before, 3.10 5.95 5.07 after |
| Device | Apple M1, vendor 0x106b, device 0x0064 |
| Driver | KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89), driver version 26.2.99, `--driver kosmickrisp` |
| Vulkan | the device's API 1.4.363, the instance's 1.4.363 |
| Loader | the Vulkan SDK 1.4.363.1's |
| Validation | the pinned layer 1.4.363.1's core, synchronisation (with load after store) and thread-safety validation, each canary run in a process of its own first |
| Presentation | a window, the present thread drawing each frame's offscreen target to the swapchain's image; the display held awake by the caller |
| Ring memory | type 0 of 1, DEVICE_LOCAL + HOST_VISIBLE + HOST_COHERENT + HOST_CACHED (0x000f): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `DYLD_FALLBACK_LIBRARY_PATH=<sdk>/lib`, `VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/libkosmickrisp_icd.json`, `VK_IMPLICIT_LAYER_PATH=target/measure/triangle/layers`, `VK_LAYER_PATH=target/measure/triangle/no-layers`, `XDG_CONFIG_HOME=target/measure/triangle/no-layers`, `XDG_DATA_HOME=target/measure/triangle/no-layers`, `XDG_CONFIG_DIRS=target/measure/triangle/no-layers`, `XDG_DATA_DIRS=target/measure/triangle/no-layers`, `VK_KHRONOS_VALIDATION_VALIDATE_CORE=true`, `VK_KHRONOS_VALIDATION_VALIDATE_SYNC=true`, `VK_KHRONOS_VALIDATION_SYNCVAL_LOAD_OP_AFTER_STORE_OP_VALIDATION=true`, `VK_KHRONOS_VALIDATION_THREAD_SAFETY=true`, `VK_KHRONOS_VALIDATION_OBJECT_LIFETIME=true`, `VK_KHRONOS_VALIDATION_STATELESS_PARAM=true`, `VK_KHRONOS_VALIDATION_GPUAV_ENABLE=false`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1`, `LACTOSE_GPU_SHADERS=target/measure/shaders/shaders` |
| Present split | the frames that drew split between queued (`drew`), `held`, `shed` and `dropped` as this one run's present thread met them: another run splits them otherwise, and criterion 1 reads none of them |

## Figures

| Figure | Value |
|---|---|
| `canary.canary_core_validation_reports_a_wrong_layout` | heard 1 |
| `canary.canary_synchronisation_validation_reports_a_race` | heard 1 |
| `canary.canary_load_after_store_validation_reports_a_kept_target` | heard 1 |
| `canary.canary_synchronisation_validation_reports_a_race_across_queues` | skipped, compute shares the graphics queue |
| `canary.canary_synchronisation_validation_reports_a_race_across_submits` | heard 1 |
| `canary.canary_thread_safety_validation_reports_a_queue_used_on_two_threads` | heard 1 |
| `canary.each_validator_reports_its_canary` | heard 2 |
| `run` | exit status: 0 |
| `frames` | 600 |
| `drew` | 301 |
| `held` | 299 |
| `shed` | 0 |
| `dropped` | 0 |
| `busy` | 0 |
| `messages` | 0 |
| `counts.drawn` | 1044 |
| `counts.clear` | 195304 |
| `counts.margin` | 260 |
| `surely` | 227, 213, 43, 135, 249, 144, 33 |
| `validator_messages` | 0 |
| `driver_lines` | 0 |
| `criterion` | met |

## Output

```text
lactose-rhi-vulkan device::canary_core_validation_reports_a_wrong_layout: passed
  message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-09600", text: "vkQueueSubmit2(): pSubmits[0] command buffer VkCommandBuffer 0x75eb234000 expects VkImage 0x130000000013 (subresource: aspectMask = VK_IMAGE_ASPECT_COLOR_BIT, mipLevel = 0, arrayLayer = 0) to be in layout VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL--instead, current layout is VK_IMAGE_LAYOUT_UNDEFINED.\nThe Vulkan spec states: If a descriptor with type equal to any of VK_DESCRIPTOR_TYPE_SAMPLE_WEIGHT_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_BLOCK_MATCH_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, or VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT is accessed as a result of this command, all image subresources identified by that descriptor must be in the image layout identified when the descriptor was written (https://vulkan.lunarg.com/doc/view/1.4.363.1/mac/antora/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-09600)" }
lactose-rhi-vulkan device::canary_synchronisation_validation_reports_a_race: passed
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-WRITE-AFTER-WRITE", text: "vkCmdCopyBuffer(): WRITE_AFTER_WRITE hazard detected. vkCmdCopyBuffer writes to VkBuffer 0x130000000013, which was previously written by another vkCmdCopyBuffer command. \nNo sufficient synchronization is present to ensure that a write (VK_ACCESS_2_TRANSFER_WRITE_BIT) at VK_PIPELINE_STAGE_2_COPY_BIT does not conflict with a prior write of the same type at the same stage.\nBuffer copy region 0: {\n  offset = 0,\n  size = 4096\n}\n" }
lactose-rhi-vulkan device::canary_load_after_store_validation_reports_a_kept_target: passed
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-READ-AFTER-WRITE", text: "vkCmdBeginRendering(): READ_AFTER_WRITE hazard detected. vkCmdBeginRendering reads pRenderingInfo.pColorAttachments[0] (VkImageView 0x130000000013, loadOp VK_ATTACHMENT_LOAD_OP_LOAD), which was previously written at the end of the render pass instance (vkCmdEndRendering) by the attachment storeOp. \nNo sufficient synchronization is present to ensure that a read (VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT) at VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT does not conflict with a prior write (VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT) at the same stage." }
lactose-rhi-vulkan device::canary_synchronisation_validation_reports_a_race_across_queues: skipped, compute shares the graphics queue
lactose-rhi-vulkan device::canary_synchronisation_validation_reports_a_race_across_submits: passed
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-WRITE-AFTER-WRITE", text: "vkQueueSubmit2(): pSubmits[0].pCommandBufferInfos[0] WRITE_AFTER_WRITE hazard detected. vkCmdCopyBuffer (from VkCommandBuffer 0x79d0294000 submitted on the current VkQueue 0x79c2ddb1a8) writes to VkBuffer 0x130000000013, which was previously written by another vkCmdCopyBuffer command (from VkCommandBuffer 0x79d0290000 submitted on VkQueue 0x79c2ddb1a8). \nNo sufficient synchronization is present to ensure that a write (VK_ACCESS_2_TRANSFER_WRITE_BIT) at VK_PIPELINE_STAGE_2_COPY_BIT does not conflict with a prior write of the same type at the same stage.\nBuffer copy region 0: {\n  offset = 0,\n  size = 4096\n}\n" }
  a lag's rounds timed from 65536: 1048576 rounds in 30.471917ms
lactose-rhi-vulkan canary::canary_thread_safety_validation_reports_a_queue_used_on_two_threads: passed
  message: Message { source: Validation, severity: Error, id: "UNASSIGNED-Threading-MultipleThreads-Write", text: "vkQueueSubmit2(): THREADING ERROR : object of type VkQueue is simultaneously used in current thread 0x16fd43000 \"canary::canary_thread_safety_validation_reports_a_queue_used_on\" (vkQueueSubmit2) and thread 0x1702ff000 (vkQueueWaitIdle)" }
  a lag's rounds timed from 65536: 1048576 rounds in 30.361958ms
lactose-rhi-vulkan conformance::each_validator_reports_its_canary: passed
  message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-09600", text: "vkQueueSubmit2(): pSubmits[0] command buffer VkCommandBuffer 0x7668e34000 expects VkImage 0x210000000021 (subresource: aspectMask = VK_IMAGE_ASPECT_COLOR_BIT, mipLevel = 0, arrayLayer = 0) to be in layout VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL--instead, current layout is VK_IMAGE_LAYOUT_UNDEFINED.\nThe Vulkan spec states: If a descriptor with type equal to any of VK_DESCRIPTOR_TYPE_SAMPLE_WEIGHT_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_BLOCK_MATCH_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, or VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT is accessed as a result of this command, all image subresources identified by that descriptor must be in the image layout identified when the descriptor was written (https://vulkan.lunarg.com/doc/view/1.4.363.1/mac/antora/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-09600)" }
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-WRITE-AFTER-WRITE", text: "vkCmdCopyBuffer(): WRITE_AFTER_WRITE hazard detected. vkCmdCopyBuffer writes to VkBuffer 0x3a000000003a, which was previously written by another vkCmdCopyBuffer command. \nNo sufficient synchronization is present to ensure that a write (VK_ACCESS_2_TRANSFER_WRITE_BIT) at VK_PIPELINE_STAGE_2_COPY_BIT does not conflict with a prior write of the same type at the same stage.\nBuffer copy region 0: {\n  offset = 0,\n  size = 256\n}\n" }
lactose-app-client --fixed: passed
gpu: lactose-app-client, its standard output in full:
Outcome { packs: 0, frames: 600, drew: 301, held: 299, shed: 0, dropped: 0, busy: 0, counts: Some(Counts { drawn: 1044, clear: 195304, margin: 260 }), surely: Some([227, 213, 43, 135, 249, 144, 33]), messages: 0 }
gpu: lactose-app-client, its standard error in full:
2026-12-08T07:51:48.248315Z  INFO lactose_app_client: DeviceInfo { backend: "vulkan", adapter: "Apple M1", driver: "KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89)" }
2026-12-08T07:51:48.248333Z  INFO lactose_app_client: QueueLayout { compute: Shared, present: Shared }
2026-12-08T07:51:53.226840Z  INFO lane{name="present"}: lactose_app_client: the present side's close: 301 calls, 0 of them began with their oldest read pending, 0 resets of a reached encoder refused
```
