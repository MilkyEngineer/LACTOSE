# triangle under system, laptop-windows, 2026-12-08

Milestone 2's criterion 1: the client binary's fixed-frame run of 600 frames and seven instances under every validator the host's pinned layer has, the last frame's offscreen target read back and held to the CPU reference, and each validator's canary in a process of its own beside it. Threshold: no pixel outside decision 5.1's margin wrong, each canary heard, no other message and nothing at warn or above (milestone 2 plan, section 4, criterion 1; decision 5.10).

| | |
|---|---|
| CPU | 12th Gen Intel(R) Core(TM) i7-12650H (windows Microsoft Windows [Version 10.0.26300.9974], x86_64) |
| Topology | 6 performance + 4 efficiency cores, as the executor detected them |
| Workers | 6 frame workers, the default executor's |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure extract-50k remote-upload-5k triangle gpu-cost frame-pace rhi-conformance --driver system --adapter NVIDIA GeForce RTX 4070 Laptop GPU`, which ran `target/release/lactose-app-client --shaders target/measure/shaders/shaders --cache target/measure/triangle/system/pipeline-cache.bin --adapter 'NVIDIA GeForce RTX 4070 Laptop GPU' --fixed 600 target/measure/triangle/system/dump` |
| Processor idle | 84.8% over the run |
| Device | NVIDIA GeForce RTX 4070 Laptop GPU, vendor 0x10de, device 0x2820 |
| Driver | NVIDIA 610.78, driver version 610.78.0.0, `--driver system` |
| Vulkan | the device's API 1.4.341, the instance's 1.4.363 |
| Loader | the system's, instance version 1.4.363 |
| Validation | the pinned layer 1.4.363.1's core, synchronisation (with load after store) and thread-safety validation, each canary run in a process of its own first |
| Presentation | a window, the present thread drawing each frame's offscreen target to the swapchain's image; the display held awake by the caller |
| Ring memory | type 2 of 5, HOST_VISIBLE + HOST_COHERENT (0x0006): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `VK_LOADER_DRIVERS_DISABLE=*dzn_icd.*`, `VK_IMPLICIT_LAYER_PATH=target/measure/triangle/layers`, `VK_LAYER_PATH=target/measure/triangle/no-layers`, `VK_KHRONOS_VALIDATION_VALIDATE_CORE=true`, `VK_KHRONOS_VALIDATION_VALIDATE_SYNC=true`, `VK_KHRONOS_VALIDATION_SYNCVAL_LOAD_OP_AFTER_STORE_OP_VALIDATION=true`, `VK_KHRONOS_VALIDATION_THREAD_SAFETY=true`, `VK_KHRONOS_VALIDATION_OBJECT_LIFETIME=true`, `VK_KHRONOS_VALIDATION_STATELESS_PARAM=true`, `VK_KHRONOS_VALIDATION_GPUAV_ENABLE=false`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1`, `LACTOSE_GPU_SHADERS=target/measure/shaders/shaders`, `LACTOSE_GPU_ADAPTER=NVIDIA GeForce RTX 4070 Laptop GPU` |
| Present split | the frames that drew split between queued (`drew`), `held`, `shed` and `dropped` as this one run's present thread met them: another run splits them otherwise, and criterion 1 reads none of them |

## Figures

| Figure | Value |
|---|---|
| `canary.canary_core_validation_reports_a_wrong_layout` | heard 1 |
| `canary.canary_synchronisation_validation_reports_a_race` | heard 1 |
| `canary.canary_load_after_store_validation_reports_a_kept_target` | heard 1 |
| `canary.canary_synchronisation_validation_reports_a_race_across_queues` | heard 1 |
| `canary.canary_synchronisation_validation_reports_a_race_across_submits` | heard 1 |
| `canary.canary_thread_safety_validation_reports_a_queue_used_on_two_threads` | heard 1 |
| `canary.each_validator_reports_its_canary` | heard 2 |
| `run` | exit code: 0 |
| `frames` | 600 |
| `drew` | 596 |
| `held` | 0 |
| `shed` | 0 |
| `dropped` | 4 |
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
  message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-09600", text: "vkQueueSubmit2(): pSubmits[0] command buffer VkCommandBuffer 0x21c94b670d0 expects VkImage 0x140000000014 (subresource: aspectMask = VK_IMAGE_ASPECT_COLOR_BIT, mipLevel = 0, arrayLayer = 0) to be in layout VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL--instead, current layout is VK_IMAGE_LAYOUT_UNDEFINED.\nThe Vulkan spec states: If a descriptor with type equal to any of VK_DESCRIPTOR_TYPE_SAMPLE_WEIGHT_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_BLOCK_MATCH_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, or VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT is accessed as a result of this command, all image subresources identified by that descriptor must be in the image layout identified when the descriptor was written (https://docs.vulkan.org/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-09600)" }
lactose-rhi-vulkan device::canary_synchronisation_validation_reports_a_race: passed
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-WRITE-AFTER-WRITE", text: "vkCmdCopyBuffer(): WRITE_AFTER_WRITE hazard detected. vkCmdCopyBuffer writes to VkBuffer 0x140000000014, which was previously written by another vkCmdCopyBuffer command. \nNo sufficient synchronization is present to ensure that a write (VK_ACCESS_2_TRANSFER_WRITE_BIT) at VK_PIPELINE_STAGE_2_COPY_BIT does not conflict with a prior write of the same type at the same stage.\nBuffer copy region 0: {\n  offset = 0,\n  size = 4096\n}\n" }
lactose-rhi-vulkan device::canary_load_after_store_validation_reports_a_kept_target: passed
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-READ-AFTER-WRITE", text: "vkCmdBeginRendering(): READ_AFTER_WRITE hazard detected. vkCmdBeginRendering reads pRenderingInfo.pColorAttachments[0] (VkImageView 0x140000000014, loadOp VK_ATTACHMENT_LOAD_OP_LOAD), which was previously written at the end of the render pass instance (vkCmdEndRendering) by the attachment storeOp. \nNo sufficient synchronization is present to ensure that a read (VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT) at VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT does not conflict with a prior write (VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT) at the same stage." }
lactose-rhi-vulkan device::canary_synchronisation_validation_reports_a_race_across_queues: passed
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-WRITE-RACING-WRITE", text: "vkQueueSubmit2(): pSubmits[0].pCommandBufferInfos[0] WRITE_RACING_WRITE hazard detected. vkCmdPipelineBarrier2 (from VkCommandBuffer 0x20632b4a8d0 submitted on the current VkQueue 0x20632ac23d0) performs image layout transition on the VkImage 0x120000000012, which was previously written at the end of the render pass instance (vkCmdEndRendering) by the attachment storeOp (from VkCommandBuffer 0x20632b470d0 submitted on VkQueue 0x20632ac14d0). \nThe RACING hazard means the two submissions on different queues are not synchronized with each other, so the order of their accesses is undefined. Synchronize the submissions so that one runs before the other.\npImageMemoryBarriers[0]: {\n  srcStageMask = VK_PIPELINE_STAGE_2_ALL_COMMANDS_BIT,\n  srcAccessMask = VK_ACCESS_2_MEMORY_WRITE_BIT,\n  dstStageMask = VK_PIPELINE_STAGE_2_COPY_BIT,\n  dstAccessMask = VK_ACCESS_2_TRANSFER_READ_BIT,\n}\n" }
  a lag's rounds timed from 65536: 8388608 rounds in 28.9385ms
lactose-rhi-vulkan device::canary_synchronisation_validation_reports_a_race_across_submits: passed
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-WRITE-AFTER-WRITE", text: "vkQueueSubmit2(): pSubmits[0].pCommandBufferInfos[0] WRITE_AFTER_WRITE hazard detected. vkCmdCopyBuffer (from VkCommandBuffer 0x25e0040a8d0 submitted on the current VkQueue 0x25e003814d0) writes to VkBuffer 0x140000000014, which was previously written by another vkCmdCopyBuffer command (from VkCommandBuffer 0x25e004070d0 submitted on VkQueue 0x25e003814d0). \nNo sufficient synchronization is present to ensure that a write (VK_ACCESS_2_TRANSFER_WRITE_BIT) at VK_PIPELINE_STAGE_2_COPY_BIT does not conflict with a prior write of the same type at the same stage.\nBuffer copy region 0: {\n  offset = 0,\n  size = 4096\n}\n" }
  a lag's rounds timed from 65536: 8388608 rounds in 25.13285ms
lactose-rhi-vulkan canary::canary_thread_safety_validation_reports_a_queue_used_on_two_threads: passed
  message: Message { source: Validation, severity: Error, id: "UNASSIGNED-Threading-MultipleThreads-Write", text: "vkQueueSubmit2(): THREADING ERROR : object of type VkQueue is simultaneously used in current thread 7508 \"canary::canary_thread_safety_validation_reports_a_queue_used_on_two_threads\" (vkQueueSubmit2) and thread 9072 (vkQueueWaitIdle)" }
  a lag's rounds timed from 65536: 16777216 rounds in 49.4581ms
lactose-rhi-vulkan conformance::each_validator_reports_its_canary: passed
  message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-09600", text: "vkQueueSubmit2(): pSubmits[0] command buffer VkCommandBuffer 0x1e4ad3370d0 expects VkImage 0x120000000012 (subresource: aspectMask = VK_IMAGE_ASPECT_COLOR_BIT, mipLevel = 0, arrayLayer = 0) to be in layout VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL--instead, current layout is VK_IMAGE_LAYOUT_UNDEFINED.\nThe Vulkan spec states: If a descriptor with type equal to any of VK_DESCRIPTOR_TYPE_SAMPLE_WEIGHT_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_BLOCK_MATCH_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, or VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT is accessed as a result of this command, all image subresources identified by that descriptor must be in the image layout identified when the descriptor was written (https://docs.vulkan.org/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-09600)" }
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-WRITE-AFTER-WRITE", text: "vkCmdCopyBuffer(): WRITE_AFTER_WRITE hazard detected. vkCmdCopyBuffer writes to VkBuffer 0x140000000014, which was previously written by another vkCmdCopyBuffer command. \nNo sufficient synchronization is present to ensure that a write (VK_ACCESS_2_TRANSFER_WRITE_BIT) at VK_PIPELINE_STAGE_2_COPY_BIT does not conflict with a prior write of the same type at the same stage.\nBuffer copy region 0: {\n  offset = 0,\n  size = 256\n}\n" }
lactose-app-client --fixed: passed
gpu: lactose-app-client, its standard output in full:
Outcome { packs: 0, frames: 600, drew: 596, held: 0, shed: 0, dropped: 4, busy: 0, counts: Some(Counts { drawn: 1044, clear: 195304, margin: 260 }), surely: Some([227, 213, 43, 135, 249, 144, 33]), messages: 0 }
gpu: lactose-app-client, its standard error in full:
2026-12-08T20:05:31.800302Z  INFO lactose_app_client: DeviceInfo { backend: "vulkan", adapter: "NVIDIA GeForce RTX 4070 Laptop GPU", driver: "NVIDIA 610.78" }
2026-12-08T20:05:31.800351Z  INFO lactose_app_client: QueueLayout { compute: Own, present: Own }
2026-12-08T20:05:35.966001Z  INFO lane{name="present"}: lactose_app_client: the present side's close: 596 calls, 65 of them began with their oldest read pending, 0 resets of a reached encoder refused
```
