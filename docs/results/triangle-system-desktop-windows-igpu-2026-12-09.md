# triangle under system, desktop-windows-igpu, 2026-12-09

Milestone 2's criterion 1: the client binary's fixed-frame run of 600 frames and seven instances under every validator the host's pinned layer has, the last frame's offscreen target read back and held to the CPU reference, and each validator's canary in a process of its own beside it. Threshold: no pixel outside decision 5.1's margin wrong, each canary heard, no other message and nothing at warn or above (milestone 2 plan, section 4, criterion 1; decision 5.10).

| | |
|---|---|
| CPU | AMD Ryzen 9 9950X 16-Core Processor (windows Microsoft Windows [Version 10.0.26200.9974], x86_64) |
| Topology | 15 performance + 0 efficiency cores, as the executor detected them |
| Workers | 15 frame workers, the default executor's |
| Commit | `dfd276d15577` |
| Profile | release |
| Command | `cargo xtask measure triangle gpu-cost frame-pace rhi-conformance --driver system --adapter (TM)`, which ran `target/release/lactose-app-client --shaders target/measure/shaders/shaders --cache target/measure/triangle/system/pipeline-cache.bin --adapter '(TM)' --fixed 600 target/measure/triangle/system/dump` |
| Processor idle | unavailable: the run took 0.2 s, and the sampler printed no sample in it |
| Device | AMD Radeon(TM) Graphics, vendor 0x1002, device 0x13c0 |
| Driver | AMD proprietary driver 26.11.2 (AMD proprietary shader compiler), driver version 2.0.353, `--driver system` |
| Vulkan | the device's API 1.4.315, the instance's 1.4.363 |
| Loader | the system's, instance version 1.4.363 |
| Validation | the pinned layer 1.4.363.1's core, synchronisation (with load after store) and thread-safety validation, each canary run in a process of its own first |
| Presentation | a window, the present thread drawing each frame's offscreen target to the swapchain's image; the display held awake by the caller |
| Ring memory | type 1 of 16, HOST_VISIBLE + HOST_COHERENT (0x0006): the first `lactose-rhi-vulkan` chooses for `MemoryClass::Upload`, the buffer's own memory-type bits unreported |
| Environment | `VK_LOADER_DRIVERS_DISABLE=*dzn_icd.*`, `VK_IMPLICIT_LAYER_PATH=target/measure/triangle/layers`, `VK_LAYER_PATH=target/measure/triangle/no-layers`, `VK_KHRONOS_VALIDATION_VALIDATE_CORE=true`, `VK_KHRONOS_VALIDATION_VALIDATE_SYNC=true`, `VK_KHRONOS_VALIDATION_SYNCVAL_LOAD_OP_AFTER_STORE_OP_VALIDATION=true`, `VK_KHRONOS_VALIDATION_THREAD_SAFETY=true`, `VK_KHRONOS_VALIDATION_OBJECT_LIFETIME=true`, `VK_KHRONOS_VALIDATION_STATELESS_PARAM=true`, `VK_KHRONOS_VALIDATION_GPUAV_ENABLE=false`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1`, `LACTOSE_GPU_SHADERS=target/measure/shaders/shaders`, `LACTOSE_GPU_ADAPTER=(TM)` |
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
| `run` | exit code: 1 |
| `criterion` | not met: the run: the client ended with exit code: 1 before it logged its device, so it ran on no adapter `--adapter (TM)` names: `lactose-app-client: Unsupported: AMD Radeon(TM) Graphics lacks VK_KHR_swapchain or VK_EXT_ or VK_KHR_swapchain_maintenance1` (no figure of it is recorded) |

## Output

```text
lactose-rhi-vulkan device::canary_core_validation_reports_a_wrong_layout: passed
  message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-09600", text: "vkQueueSubmit2(): pSubmits[0] command buffer VkCommandBuffer 0x24f4d15e780 expects VkImage 0x140000000014 (subresource: aspectMask = VK_IMAGE_ASPECT_COLOR_BIT, mipLevel = 0, arrayLayer = 0) to be in layout VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL--instead, current layout is VK_IMAGE_LAYOUT_UNDEFINED.\nThe Vulkan spec states: If a descriptor with type equal to any of VK_DESCRIPTOR_TYPE_SAMPLE_WEIGHT_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_BLOCK_MATCH_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, or VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT is accessed as a result of this command, all image subresources identified by that descriptor must be in the image layout identified when the descriptor was written (https://docs.vulkan.org/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-09600)" }
lactose-rhi-vulkan device::canary_synchronisation_validation_reports_a_race: passed
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-WRITE-AFTER-WRITE", text: "vkCmdCopyBuffer(): WRITE_AFTER_WRITE hazard detected. vkCmdCopyBuffer writes to VkBuffer 0x140000000014, which was previously written by another vkCmdCopyBuffer command. \nNo sufficient synchronization is present to ensure that a write (VK_ACCESS_2_TRANSFER_WRITE_BIT) at VK_PIPELINE_STAGE_2_COPY_BIT does not conflict with a prior write of the same type at the same stage.\nBuffer copy region 0: {\n  offset = 0,\n  size = 4096\n}\n" }
lactose-rhi-vulkan device::canary_load_after_store_validation_reports_a_kept_target: passed
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-READ-AFTER-WRITE", text: "vkCmdBeginRendering(): READ_AFTER_WRITE hazard detected. vkCmdBeginRendering reads pRenderingInfo.pColorAttachments[0] (VkImageView 0x140000000014, loadOp VK_ATTACHMENT_LOAD_OP_LOAD), which was previously written at the end of the render pass instance (vkCmdEndRendering) by the attachment storeOp. \nNo sufficient synchronization is present to ensure that a read (VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT) at VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT does not conflict with a prior write (VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT) at the same stage." }
lactose-rhi-vulkan device::canary_synchronisation_validation_reports_a_race_across_queues: passed
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-WRITE-RACING-WRITE", text: "vkQueueSubmit2(): pSubmits[0].pCommandBufferInfos[0] WRITE_RACING_WRITE hazard detected. vkCmdPipelineBarrier2 (from VkCommandBuffer 0x27e4a3c8b80 submitted on the current VkQueue 0x27e48dd6db0) performs image layout transition on the VkImage 0x120000000012, which was previously written at the end of the render pass instance (vkCmdEndRendering) by the attachment storeOp (from VkCommandBuffer 0x27e4a3c0770 submitted on VkQueue 0x27e4a3011c0). \nThe RACING hazard means the two submissions on different queues are not synchronized with each other, so the order of their accesses is undefined. Synchronize the submissions so that one runs before the other.\npImageMemoryBarriers[0]: {\n  srcStageMask = VK_PIPELINE_STAGE_2_ALL_COMMANDS_BIT,\n  srcAccessMask = VK_ACCESS_2_MEMORY_WRITE_BIT,\n  dstStageMask = VK_PIPELINE_STAGE_2_COPY_BIT,\n  dstAccessMask = VK_ACCESS_2_TRANSFER_READ_BIT,\n}\n" }
  a lag's rounds timed from 65536: 2097152 rounds in 26.6672ms
lactose-rhi-vulkan device::canary_synchronisation_validation_reports_a_race_across_submits: passed
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-WRITE-AFTER-WRITE", text: "vkQueueSubmit2(): pSubmits[0].pCommandBufferInfos[0] WRITE_AFTER_WRITE hazard detected. vkCmdCopyBuffer (from VkCommandBuffer 0x2190a2fcae0 submitted on the current VkQueue 0x2190a251ad0) writes to VkBuffer 0x140000000014, which was previously written by another vkCmdCopyBuffer command (from VkCommandBuffer 0x2190a2d4210 submitted on VkQueue 0x2190a251ad0). \nNo sufficient synchronization is present to ensure that a write (VK_ACCESS_2_TRANSFER_WRITE_BIT) at VK_PIPELINE_STAGE_2_COPY_BIT does not conflict with a prior write of the same type at the same stage.\nBuffer copy region 0: {\n  offset = 0,\n  size = 4096\n}\n" }
  a lag's rounds timed from 65536: 2097152 rounds in 26.9092ms
lactose-rhi-vulkan canary::canary_thread_safety_validation_reports_a_queue_used_on_two_threads: passed
  message: Message { source: Validation, severity: Error, id: "UNASSIGNED-Threading-MultipleThreads-Write", text: "vkQueueSubmit2(): THREADING ERROR : object of type VkQueue is simultaneously used in current thread 37940 \"canary::canary_thread_safety_validation_reports_a_queue_used_on_two_threads\" (vkQueueSubmit2) and thread 43024 (vkQueueWaitIdle)" }
  a lag's rounds timed from 65536: 2097152 rounds in 26.5692ms
lactose-rhi-vulkan conformance::each_validator_reports_its_canary: passed
  message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-09600", text: "vkQueueSubmit2(): pSubmits[0] command buffer VkCommandBuffer 0x1fd4a3f8020 expects VkImage 0x120000000012 (subresource: aspectMask = VK_IMAGE_ASPECT_COLOR_BIT, mipLevel = 0, arrayLayer = 0) to be in layout VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL--instead, current layout is VK_IMAGE_LAYOUT_UNDEFINED.\nThe Vulkan spec states: If a descriptor with type equal to any of VK_DESCRIPTOR_TYPE_SAMPLE_WEIGHT_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_BLOCK_MATCH_IMAGE_QCOM, VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, or VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT is accessed as a result of this command, all image subresources identified by that descriptor must be in the image layout identified when the descriptor was written (https://docs.vulkan.org/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-09600)" }
  message: Message { source: Validation, severity: Error, id: "SYNC-HAZARD-WRITE-AFTER-WRITE", text: "vkCmdCopyBuffer(): WRITE_AFTER_WRITE hazard detected. vkCmdCopyBuffer writes to VkBuffer 0x140000000014, which was previously written by another vkCmdCopyBuffer command. \nNo sufficient synchronization is present to ensure that a write (VK_ACCESS_2_TRANSFER_WRITE_BIT) at VK_PIPELINE_STAGE_2_COPY_BIT does not conflict with a prior write of the same type at the same stage.\nBuffer copy region 0: {\n  offset = 0,\n  size = 256\n}\n" }
lactose-app-client --fixed: FAILED, the client ended with exit code: 1 before it logged its device, so it ran on no adapter `--adapter (TM)` names: `lactose-app-client: Unsupported: AMD Radeon(TM) Graphics lacks VK_KHR_swapchain or VK_EXT_ or VK_KHR_swapchain_maintenance1`
  ended with exit code: 1
  standard output: nothing
  standard error, its last 1 of 1 line(s):
    lactose-app-client: Unsupported: AMD Radeon(TM) Graphics lacks VK_KHR_swapchain or VK_EXT_ or VK_KHR_swapchain_maintenance1
gpu: lactose-app-client, its standard output: nothing
gpu: lactose-app-client, its standard error in full:
lactose-app-client: Unsupported: AMD Radeon(TM) Graphics lacks VK_KHR_swapchain or VK_EXT_ or VK_KHR_swapchain_maintenance1
```
