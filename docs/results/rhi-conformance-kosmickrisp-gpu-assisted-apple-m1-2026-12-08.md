# rhi-conformance under kosmickrisp-gpu-assisted, apple-m1, 2026-12-08

Milestone 2's criterion 2: the gate's Vulkan step, every device test of `lactose-rhi-vulkan`, `lactose-render-graph`, `lactose-renderer` and `lactose-app-client` in a process of its own under the pinned layer, the validators' canaries first: the cases run, the capabilities the device reports, each canary's message and the count of other messages by source. Threshold: decision 5.10's rule: every case passes or skips for a reason it names, each canary is heard, and no other message is sent (milestone 2 plan, section 4 and criterion 2).

| | |
|---|---|
| CPU | Apple M1 (macos 27.2.1, aarch64) |
| Commit | `dfd276d15577` |
| Command | `cargo xtask measure --all`, which ran `cargo xtask gpu --driver kosmickrisp --only vulkan --gpu-assisted` |
| Load average | 2.35 2.10 2.15 before, 1.87 1.99 1.99 after |
| Adapter | Apple M1, the loader's first device (no `--adapter`) |
| Device | Apple M1, vendor 0x106b, device 0x0064 |
| Driver | KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89), driver version 26.2.99, `--driver kosmickrisp` |
| Vulkan | the device's API 1.4.363, the instance's 1.4.363 |
| Loader | the Vulkan SDK 1.4.363.1's |
| Device info | `DeviceInfo { backend: "vulkan", adapter: "Apple M1", driver: "KosmicKrisp vulkan-sdk-1.4.363 (git-269a955c89)" }` |
| Shaders | Slang 2026.20 |
| Validation | VK_LAYER_KHRONOS_validation 1.4.363 of the Vulkan SDK 1.4.363.1, library `<sdk>/lib/libVkLayer_khronos_validation.dylib`, loaded from the implicit layer path alone, no loader or layer settings file in reach: `VK_KHRONOS_VALIDATION_VALIDATE_CORE=false`, `VK_KHRONOS_VALIDATION_VALIDATE_SYNC=false`, `VK_KHRONOS_VALIDATION_THREAD_SAFETY=true`, `VK_KHRONOS_VALIDATION_OBJECT_LIFETIME=true`, `VK_KHRONOS_VALIDATION_STATELESS_PARAM=true`, `VK_KHRONOS_VALIDATION_GPUAV_ENABLE=true`, `VK_KHRONOS_VALIDATION_GPUAV_SAFE_MODE=true`, `VK_KHRONOS_VALIDATION_GPUAV_SHADER_SANITIZER=false`, `VK_KHRONOS_VALIDATION_MESSAGE_ID_FILTER=WARNING-Setting-Limit-Adjusted` |
| Environment | `DYLD_FALLBACK_LIBRARY_PATH=<sdk>/lib`, `VK_DRIVER_FILES=<sdk>/share/vulkan/icd.d/libkosmickrisp_icd.json`, `VK_IMPLICIT_LAYER_PATH=target/gpu/layers`, `VK_LAYER_PATH=target/gpu/no-layers`, `XDG_CONFIG_HOME=target/gpu/no-layers`, `XDG_DATA_HOME=target/gpu/no-layers`, `XDG_CONFIG_DIRS=target/gpu/no-layers`, `XDG_DATA_DIRS=target/gpu/no-layers`, `MVK_CONFIG_LOG_LEVEL=2`, `MESA_VK_IGNORE_CONFORMANCE_WARNING=1`, `LACTOSE_GPU_SHADERS=target/gpu/shaders` |
| Inherited and cleared | none |

## Cases run

246 entries, the gate's `failed: 0`: 18 skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface; 165 passed; 1 skipped, core validation is off; 31 skipped, a case of a check the null backend alone makes; 13 skipped, compute shares the graphics queue; 9 skipped, the run has no window for a swapchain; 4 skipped, the harness cannot lose a device; 1 skipped, compute has no queue of its own; 1 skipped, every optional capability a draw needs is reported; 1 skipped, GPU-assisted validation aborts at exit over a leaked device; 1 skipped, compute shares the graphics queue, and one queue never tears a frame; 1 skipped, compute shares the graphics queue, so no wait crosses queues.

| Package | Case | Verdict |
|---|---|---|
| `lactose-rhi-vulkan` | `swapchain::tests::a_driver_swapchain_outlives_the_batch_that_waits_for_its_acquire` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::a_drop_after_a_present_the_driver_did_not_take_keeps_its_semaphores_past_that_batch` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::a_drop_behind_a_held_submit_on_the_shared_queue_lets_a_swapchain_be_made_again` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::a_drop_that_leaks_leaks_the_device_and_refuses_a_second_swapchain` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::a_drop_whose_batch_for_an_acquire_failed_leaks_the_device` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::a_failed_resize_is_stale_until_a_later_resize` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::a_frame_submit_pending_on_a_swapchain_image_keeps_it_past_a_resize_or_the_drop` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::a_present_beside_a_frame_thread_is_decided_by_its_submit` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::a_present_refused_with_nothing_enqueued_is_stale_until_a_resize` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::a_present_semaphore_whose_batch_failed_outlives_the_submit_that_signals_it` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::a_resize_whose_wait_fails_gives_up_the_acquired_image` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::a_timeline_wait_returned_early_waits_out_its_time` | passed |
| `lactose-rhi-vulkan` | `swapchain::tests::an_acquire_semaphore_reused_under_a_pending_wait_is_reported` | skipped, core validation is off |
| `lactose-rhi-vulkan` | `swapchain::tests::an_acquire_semaphore_whose_batch_failed_is_waited_for_by_a_later_one` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::an_encoder_dropped_unwinding_leaves_its_pending_image_to_the_device` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::the_encoder_of_a_submit_the_driver_refused_drops_at_once` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::tests::the_swapchains_waits_returned_early_wait_out_their_time` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `device::canary_gpu_assisted_validation_reports_a_read_past_a_buffer` | passed |
| `lactose-rhi-vulkan` | `device::canary_gpu_assisted_validation_reports_a_slot_past_the_heap` | passed |
| `lactose-rhi-vulkan` | `conformance::acquire_in_a_later_submit_than_the_wait_for_its_release_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::acquire_of_a_release_a_retake_ended_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::acquire_without_a_release_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::address_is_read_in_a_shader` | passed |
| `lactose-rhi-vulkan` | `conformance::address_of_a_buffer_without_the_usage_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::alias_read_before_its_first_write_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::aliased_image_used_without_the_alias_call_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::aliased_transients_render_in_turn` | passed |
| `lactose-rhi-vulkan` | `conformance::aliases_used_in_turn_with_the_alias_call_pass` | passed |
| `lactose-rhi-vulkan` | `conformance::attachments_of_unequal_extent_are_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::buffer_address_is_stable_and_distinct` | passed |
| `lactose-rhi-vulkan` | `conformance::buffer_declared_in_two_states_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::buffer_use_outside_its_usage_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::buffer_write_then_copy_then_read_returns_the_bytes` | passed |
| `lactose-rhi-vulkan` | `conformance::cache_corrupt_truncated_or_foreign_starts_empty` | passed |
| `lactose-rhi-vulkan` | `conformance::capabilities_are_fixed` | passed |
| `lactose-rhi-vulkan` | `conformance::clean_run_sends_no_message` | passed |
| `lactose-rhi-vulkan` | `conformance::clear_and_keep_load_as_described` | passed |
| `lactose-rhi-vulkan` | `conformance::command_outside_its_scope_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::concurrent_resource_destroyed_while_another_queue_uses_it_is_refused` | skipped, compute shares the graphics queue |
| `lactose-rhi-vulkan` | `conformance::constant_of_another_type_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::constant_the_shader_does_not_declare_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::cooked_shader_corrupt_or_truncated_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::cooked_shader_forged_under_a_valid_checksum_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::cooked_shader_of_another_version_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::cooked_shader_round_trips` | passed |
| `lactose-rhi-vulkan` | `conformance::copy_region_outside_its_resource_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::copy_regions_overlapping_in_the_destination_are_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::cross_queue_use_without_a_transfer_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::declared_buffer_in_another_state_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::declared_reader_follows_a_lagging_writer` | passed |
| `lactose-rhi-vulkan` | `conformance::declared_slot_empty_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::declared_slot_not_in_sampled_read_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::depth_state_orders_two_triangles` | passed |
| `lactose-rhi-vulkan` | `conformance::destroy_after_an_unobserved_submit_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::destroy_at_once_after_the_wait_is_accepted` | passed |
| `lactose-rhi-vulkan` | `conformance::destroy_during_host_access_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::destroy_of_a_block_an_image_is_placed_in_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::destroy_of_an_image_a_slot_holds_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::destroy_racing_a_submit_refuses_one` | passed |
| `lactose-rhi-vulkan` | `conformance::destroy_under_a_pending_submit_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::destroyed_after_recording_is_refused_at_submit` | passed |
| `lactose-rhi-vulkan` | `conformance::device_buffer_written_by_a_pass_is_read_after_it` | passed |
| `lactose-rhi-vulkan` | `conformance::device_memory_is_filled_through_a_staging_copy` | passed |
| `lactose-rhi-vulkan` | `conformance::dispatch_beyond_the_group_limit_is_refused` | passed; skipped in part, a dispatch at the limit of [2147483647, 65535, 65535] in the dimensions above 4194304 groups, which are dispatched at 4194304 |
| `lactose-rhi-vulkan` | `conformance::dispatch_indirect_reads_its_counts` | passed |
| `lactose-rhi-vulkan` | `conformance::dispatch_runs_workgroups_of_the_shaders_size` | passed |
| `lactose-rhi-vulkan` | `conformance::dispatch_writes_through_an_address` | passed |
| `lactose-rhi-vulkan` | `conformance::dispatches_of_one_pass_see_each_others_writes` | passed |
| `lactose-rhi-vulkan` | `conformance::draw_parameters_reach_the_shader` | passed |
| `lactose-rhi-vulkan` | `conformance::draw_with_nothing_bound_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::drop_that_is_not_the_last_returns_at_once` | passed |
| `lactose-rhi-vulkan` | `conformance::empty_draws_and_dispatches_record_nothing` | passed |
| `lactose-rhi-vulkan` | `conformance::encoder_in_two_submits_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::encoder_of_another_role_or_device_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::encoder_recorded_on_another_thread_submits` | passed |
| `lactose-rhi-vulkan` | `conformance::encoder_reset_while_pending_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::encoder_resubmitted_without_reset_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::flush_and_invalidate_are_accepted_where_memory_is_coherent` | passed |
| `lactose-rhi-vulkan` | `conformance::frame_submits_complete_while_a_present_is_pending` | skipped, the run has no window for a swapchain |
| `lactose-rhi-vulkan` | `conformance::graphics_on_a_compute_encoder_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::handle_of_another_device_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::heap_is_sampled_past_slot_zero` | passed |
| `lactose-rhi-vulkan` | `conformance::heap_slot_outside_the_heap_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::heap_write_after_its_reader_completes_passes` | passed |
| `lactose-rhi-vulkan` | `conformance::heap_write_racing_a_submit_refuses_one` | passed |
| `lactose-rhi-vulkan` | `conformance::heap_write_under_a_pending_reader_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::host_access_outside_the_memory_class_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::host_range_outside_the_buffer_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::host_ranges_that_do_not_overlap_are_written_at_once` | passed |
| `lactose-rhi-vulkan` | `conformance::host_signal_above_a_pending_signal_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::host_signal_below_a_pending_signal_releases_its_waiter` | passed |
| `lactose-rhi-vulkan` | `conformance::host_signal_below_a_promise_that_does_not_wait_for_it_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::host_signal_below_a_promise_whose_wait_is_met_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::host_signals_racing_on_one_timeline_keep_it_growing` | passed |
| `lactose-rhi-vulkan` | `conformance::image_of_before_a_resize_is_refused` | skipped, the run has no window for a swapchain |
| `lactose-rhi-vulkan` | `conformance::image_round_trips_through_copies` | passed |
| `lactose-rhi-vulkan` | `conformance::image_taken_while_another_queue_reads_it_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::image_use_outside_its_usage_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::index_buffer_offset_outside_or_unaligned_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::indexed_draw_past_its_index_buffer_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::indexed_indirect_draw_matches_the_reference` | passed |
| `lactose-rhi-vulkan` | `conformance::indirect_arguments_outside_or_unaligned_are_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::indirect_count_draws_where_reported` | passed |
| `lactose-rhi-vulkan` | `conformance::input_read_of_another_attachment_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::input_read_without_a_local_read_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::local_read_sees_what_the_pass_wrote` | passed |
| `lactose-rhi-vulkan` | `conformance::loss_is_returned_and_stays` | skipped, the harness cannot lose a device |
| `lactose-rhi-vulkan` | `conformance::memoryless_attachment_after_a_local_read_is_refused_where_lost` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::memoryless_attachment_kept_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::memoryless_attachment_stored_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::memoryless_g_buffer_is_lit_in_its_pass` | passed |
| `lactose-rhi-vulkan` | `conformance::memoryless_outcome_is_queryable_and_as_reported` | passed |
| `lactose-rhi-vulkan` | `conformance::memoryless_request_without_transient_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::overlapping_host_access_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::ownership_transfer_keeps_the_contents` | skipped, compute has no queue of its own |
| `lactose-rhi-vulkan` | `conformance::pass_left_open_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::pending_encoder_drop_waits_for_its_submit` | passed |
| `lactose-rhi-vulkan` | `conformance::pipeline_of_other_formats_than_its_pass_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::placement_outside_the_block_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::present_behind_an_unmet_wait_is_refused` | skipped, the run has no window for a swapchain |
| `lactose-rhi-vulkan` | `conformance::present_ids_count_up_and_display_times_follow_them` | skipped, the run has no window for a swapchain |
| `lactose-rhi-vulkan` | `conformance::present_of_an_image_not_acquired_is_refused` | skipped, the run has no window for a swapchain |
| `lactose-rhi-vulkan` | `conformance::present_of_an_image_not_in_present_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::push_outside_the_block_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::read_after_a_retake_of_an_unmet_release_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::read_of_contents_left_undefined_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::read_under_a_pending_transition_to_host_read_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::read_under_a_pending_writer_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::recording_while_pending_records_nothing` | passed |
| `lactose-rhi-vulkan` | `conformance::refused_submit_changes_nothing` | passed |
| `lactose-rhi-vulkan` | `conformance::release_and_acquire_cross_a_resource` | skipped, compute shares the graphics queue |
| `lactose-rhi-vulkan` | `conformance::resize_with_a_present_pending_is_refused` | skipped, the run has no window for a swapchain |
| `lactose-rhi-vulkan` | `conformance::retake_after_a_store_on_one_queue_is_clean` | passed |
| `lactose-rhi-vulkan` | `conformance::roles_on_one_queue_need_no_transfer` | passed |
| `lactose-rhi-vulkan` | `conformance::roles_resolve_as_the_layout_reports` | passed |
| `lactose-rhi-vulkan` | `conformance::sampled_read_under_another_queues_pending_write_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::sampler_destroyed_under_a_pending_submit_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::sampler_filters_as_described` | passed |
| `lactose-rhi-vulkan` | `conformance::sampler_table_is_bounded` | passed |
| `lactose-rhi-vulkan` | `conformance::scissor_outside_the_attachments_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::sealed_cache_round_trips` | passed |
| `lactose-rhi-vulkan` | `conformance::second_acquire_before_a_present_is_refused` | skipped, the run has no window for a swapchain |
| `lactose-rhi-vulkan` | `conformance::second_swapchain_is_refused` | skipped, the run has no window for a swapchain |
| `lactose-rhi-vulkan` | `conformance::shader_for_another_heap_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::shader_needing_an_unenabled_capability_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::shader_target_the_backend_does_not_run_is_unsupported` | passed |
| `lactose-rhi-vulkan` | `conformance::shared_and_discarded_resources_cross_without_a_transfer` | skipped, compute shares the graphics queue |
| `lactose-rhi-vulkan` | `conformance::signal_after_a_wait_for_another_signal_of_its_submit_is_refused` | skipped, compute shares the graphics queue |
| `lactose-rhi-vulkan` | `conformance::slot_written_after_its_pass_began_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::specialised_constant_changes_the_output` | passed |
| `lactose-rhi-vulkan` | `conformance::specialised_constant_of_each_type_is_read_back` | passed |
| `lactose-rhi-vulkan` | `conformance::state_follows_submission_order_not_recording_order` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::state_is_kept_for_each_mip_and_layer` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::submit_is_pending_until_its_wait_is_reached` | passed |
| `lactose-rhi-vulkan` | `conformance::submit_of_no_encoders_waits_and_signals` | passed |
| `lactose-rhi-vulkan` | `conformance::submit_racing_a_host_access_refuses_one` | passed |
| `lactose-rhi-vulkan` | `conformance::submit_signalling_no_more_than_it_waits_for_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::submit_to_the_present_role_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::submit_writing_under_a_host_access_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::submits_racing_on_one_queue_keep_their_order` | passed |
| `lactose-rhi-vulkan` | `conformance::swapchain_extent_with_a_zero_dimension_is_refused` | skipped, the run has no window for a swapchain |
| `lactose-rhi-vulkan` | `conformance::swapchain_image_on_a_frame_encoder_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::swapchain_image_used_outside_its_acquire_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::take_of_a_mip_after_an_acquire_of_another_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::teardown_succeeds_after_a_loss` | skipped, the harness cannot lose a device |
| `lactose-rhi-vulkan` | `conformance::timeline_is_signalled_waited_and_read_by_the_host` | passed |
| `lactose-rhi-vulkan` | `conformance::timeline_signalled_from_two_queues_before_the_first_is_seen_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::timeline_signalled_from_two_queues_without_a_wait_is_refused` | skipped, compute shares the graphics queue |
| `lactose-rhi-vulkan` | `conformance::timeline_value_beyond_the_difference_limit_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::timeline_value_that_does_not_grow_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::timeline_wait_times_out` | passed |
| `lactose-rhi-vulkan` | `conformance::transfer_into_host_read_is_read_back` | skipped, compute shares the graphics queue |
| `lactose-rhi-vulkan` | `conformance::transfer_out_of_host_read_is_copied` | skipped, compute shares the graphics queue |
| `lactose-rhi-vulkan` | `conformance::transition_from_another_state_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::transition_naming_a_buffer_twice_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::transition_naming_a_subresource_twice_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::transition_of_overlapping_ranges_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::transitions_of_disjoint_mips_in_one_call_pass` | passed |
| `lactose-rhi-vulkan` | `conformance::triangle_matches_the_reference` | passed |
| `lactose-rhi-vulkan` | `conformance::two_threads_record_at_once` | passed |
| `lactose-rhi-vulkan` | `conformance::undeclared_address_argument_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::undeclared_slot_argument_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::unflushed_range_at_a_submit_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::unreported_capability_is_refused` | skipped, every optional capability a draw needs is reported |
| `lactose-rhi-vulkan` | `conformance::use_after_a_write_without_a_transition_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::use_after_destruction_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::use_in_a_later_submit_than_the_waiting_change_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::use_in_another_state_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::use_under_another_queues_pending_transition_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::use_under_another_queues_pending_write_is_refused` | skipped, a case of a check the null backend alone makes |
| `lactose-rhi-vulkan` | `conformance::use_waiting_through_another_submit_passes` | skipped, compute shares the graphics queue |
| `lactose-rhi-vulkan` | `conformance::varying_the_vertex_stage_does_not_write_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::viewport_and_scissor_place_the_triangles` | passed |
| `lactose-rhi-vulkan` | `conformance::viewport_outside_its_rules_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::wait_for_a_signal_orders_its_submit_before_a_signal_of_that_timeline` | skipped, compute shares the graphics queue |
| `lactose-rhi-vulkan` | `conformance::wait_for_a_signal_orders_the_earlier_submits_of_its_queue` | skipped, compute shares the graphics queue |
| `lactose-rhi-vulkan` | `conformance::wait_is_woken_by_a_host_signal` | passed |
| `lactose-rhi-vulkan` | `conformance::wait_is_woken_by_a_loss` | skipped, the harness cannot lose a device |
| `lactose-rhi-vulkan` | `conformance::waits_are_woken_by_the_submit_that_reaches_them` | passed |
| `lactose-rhi-vulkan` | `conformance::waits_return_at_once_after_a_loss` | skipped, the harness cannot lose a device |
| `lactose-rhi-vulkan` | `conformance::warm_cache_hits_every_stage` | passed |
| `lactose-rhi-vulkan` | `conformance::workgroup_outside_its_stage_or_bounds_is_refused` | passed |
| `lactose-rhi-vulkan` | `conformance::write_mask_keeps_a_channel` | passed |
| `lactose-rhi-vulkan` | `conformance::write_under_a_pending_writer_is_refused` | passed |
| `lactose-rhi-vulkan` | `device::a_drop_while_unwinding_with_a_submit_pending_keeps_the_messengers_sink` | skipped, GPU-assisted validation aborts at exit over a leaked device |
| `lactose-rhi-vulkan` | `device::a_drop_while_unwinding_with_nothing_pending_destroys_everything` | passed |
| `lactose-rhi-vulkan` | `device::an_encoder_dropped_while_unwinding_hands_its_pools_to_the_last_holder` | passed |
| `lactose-rhi-vulkan` | `device::an_unwinding_encoder_holds_its_timestamps_until_the_device_is_idle` | passed |
| `lactose-rhi-vulkan` | `device::cache_that_fails_a_check_starts_empty` | passed |
| `lactose-rhi-vulkan` | `device::device_buffer_is_filled_through_a_staging_copy` | passed |
| `lactose-rhi-vulkan` | `device::device_reports_its_driver_and_sends_nothing_when_clean` | passed |
| `lactose-rhi-vulkan` | `device::engine_shader_makes_its_pipelines` | passed |
| `lactose-rhi-vulkan` | `device::entry_point_the_module_does_not_declare_is_refused` | passed |
| `lactose-rhi-vulkan` | `device::heap_past_the_drivers_support_is_refused` | passed |
| `lactose-rhi-vulkan` | `device::resource_past_the_devices_size_is_refused` | passed |
| `lactose-rhi-vulkan` | `device::signal_beside_another_queues_promise_in_flight_is_refused` | skipped, compute shares the graphics queue |
| `lactose-rhi-vulkan` | `device::timestamps_around_a_lagging_dispatch_read_its_lag` | passed |
| `lactose-rhi-vulkan` | `device::timestamps_in_submits_around_a_lagging_render_pass_read_its_lag` | passed |
| `lactose-rhi-vulkan` | `device::unwritable_cache_directory_is_reported_and_the_run_goes_on` | passed |
| `lactose-rhi-vulkan` | `device::workgroup_other_than_the_modules_is_refused` | passed |
| `lactose-rhi-vulkan` | `swapchain::an_encoder_keeps_its_swapchain_image_past_a_resize_or_the_drop` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::frames_in_flight_are_presented_across_a_resize` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-rhi-vulkan` | `swapchain::shutdown_with_frames_in_flight_ends_cleanly` | skipped, Unsupported: a surface without the instance extension VK_EXT_headless_surface |
| `lactose-render-graph` | `device::a_depth_transient_of_one_pass_orders_two_triangles` | passed |
| `lactose-render-graph` | `device::a_frame_after_one_that_ended_on_the_compute_queue_is_ordered_after_its_point` | skipped, compute shares the graphics queue |
| `lactose-render-graph` | `device::a_frames_encoders_are_reset_only_after_its_point` | passed |
| `lactose-render-graph` | `device::a_host_read_under_a_pending_writer_is_refused` | passed |
| `lactose-render-graph` | `device::a_host_write_under_a_pending_reader_is_read_and_one_after_the_frame_point_is_not` | passed |
| `lactose-render-graph` | `device::a_readback_left_on_its_writers_queue_is_copied_on_the_other_queue_the_next_frame` | skipped, compute shares the graphics queue |
| `lactose-render-graph` | `device::a_torn_frame_is_finished_by_the_next_and_its_point_is_reached` | skipped, compute shares the graphics queue, and one queue never tears a frame |
| `lactose-render-graph` | `device::frames_on_both_queues_read_back_what_each_pass_wrote` | passed |
| `lactose-render-graph` | `device::the_five_chains_of_two_transitions_are_clean` | passed |
| `lactose-render-graph` | `device::the_waits_across_the_queues_are_measured` | skipped, compute shares the graphics queue, so no wait crosses queues |
| `lactose-render-graph` | `device::whether_placed_images_share_bytes_is_measured` | passed |
| `lactose-renderer` | `device::a_freed_slot_produces_no_fragment` | passed |
| `lactose-renderer` | `device::a_held_frame_draws_its_own_records_though_the_next_frame_moves_them` | passed |
| `lactose-renderer` | `device::a_held_frame_draws_with_its_own_camera` | passed |
| `lactose-renderer` | `device::a_region_a_held_frame_reads_is_not_reopened` | passed |
| `lactose-renderer` | `device::a_scene_far_from_the_origin_renders_as_at_the_origin` | passed |
| `lactose-renderer` | `device::a_world_stepped_and_extracted_renders_as_the_reference` | passed |
| `lactose-renderer` | `device::many_duplicates_across_workgroups_scatter_the_kept_row` | passed |
| `lactose-renderer` | `device::slots_freed_by_one_run_and_given_by_the_next_hold_the_new_instances` | passed |
| `lactose-renderer` | `device::the_dispatches_of_two_runs_each_apply_their_own_entries` | passed |
| `lactose-app-client` | `extract::cost_of_extract_at_50k_dirty_rows` | passed |
| `lactose-app-client` | `upload::cost_of_the_remote_upload_of_5k` | passed |
| `lactose-app-client` | `gpu::cost_of_draws_and_pipelines` | passed |

## Capabilities reported

| Capability | Value |
|---|---|
| `multi_draw_indirect` | `true` |
| `indirect_count` | `true` |
| `buffer_atomics_64` | `false` |
| `memoryless_colour` | `false` |
| `memoryless_depth` | `false` |
| `memoryless_survives_local_read` | `false` |
| `coherent_host_memory` | `true` |
| `queues` | `QueueLayout { compute: Shared, present: Shared }` |
| `heap_slots` | `1024` |
| `samplers` | `64` |
| `colour_attachments` | `8` |
| `compute_groups` | `[2147483647, 65535, 65535]` |
| `viewport_extent` | `[32768, 32768]` |
| `viewport_bounds` | `[-16384, 16383]` |

## Each canary's message

The gate's canaries: device::canary_gpu_assisted_validation_reports_a_read_past_a_buffer heard 1, device::canary_gpu_assisted_validation_reports_a_slot_past_the_heap heard 6.

- `device::canary_gpu_assisted_validation_reports_a_read_past_a_buffer`: passed
  - `message: Message { source: Validation, severity: Error, id: "VUID-RuntimeSpirv-PhysicalStorageBuffer64-11819", text: "vkCmdDispatch(): Out of bounds: trying to read 4 bytes at [0x15020e8100, 0x15020e8103) but this range does not belong to any buffer.\nNearest above committed device address range is [0x15020e8000, 0x15020e8102) and has buffer:\n  VkBuffer 0x2210000000221, size: 258 bytes, range: [0x15020e8000, 0x15020e8102)\nStage = Compute.  Global invocation ID (x, y, z) = (64, 0, 0)\nCommand buffer (0x7610f90000)\n\tCompute Dispatch Index 0\nShader Module (0x21e000000021e) (internal ID 1)\nSPIR-V Instruction: %39 = OpLoad %7 %38 2 4\n(Unable to find shader source, build shader with debug info to get source information)\nThe Vulkan spec states: If the PhysicalStorageBuffer64 addressing model is enabled the pointer value of a memory access instruction in the PhysicalStorageBuffer Storage Class must reference a buffer created with the VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT usage flag set (https://vulkan.lunarg.com/doc/view/1.4.363.1/mac/antora/spec/latest/appendices/spirvenv.html#VUID-RuntimeSpirv-PhysicalStorageBuffer64-11819)" }`
- `device::canary_gpu_assisted_validation_reports_a_slot_past_the_heap`: passed
  - `message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-10068", text: "vkCmdDraw(): (set = 1, binding = 0) Index of 1024 used to index descriptor array of length 1024.\nStage = Fragment.  Fragment coord (x,y) = (0.5, 0.5). \nCommand buffer (0x7aa8b6c000)\n\tDraw Index 0\nShader Module (0x21f000000021f) (internal ID 2)\nSPIR-V Instruction: %66 = OpImageSampleImplicitLod %12 %65 %28 0\n(Unable to find shader source, build shader with debug info to get source information)\nThe Vulkan spec states: For each array of resources that is used by a bound shader, the indices used to access members of the array must be less than the descriptor count for the identified binding in the descriptor sets used by this command (https://vulkan.lunarg.com/doc/view/1.4.363.1/mac/antora/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-10068)" }`
  - `message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-10068", text: "vkCmdDraw(): (set = 1, binding = 0) Index of 1024 used to index descriptor array of length 1024.\nStage = Fragment.  Fragment coord (x,y) = (0.5, 1.5). \nCommand buffer (0x7aa8b6c000)\n\tDraw Index 0\nShader Module (0x21f000000021f) (internal ID 2)\nSPIR-V Instruction: %66 = OpImageSampleImplicitLod %12 %65 %28 0\n(Unable to find shader source, build shader with debug info to get source information)\nThe Vulkan spec states: For each array of resources that is used by a bound shader, the indices used to access members of the array must be less than the descriptor count for the identified binding in the descriptor sets used by this command (https://vulkan.lunarg.com/doc/view/1.4.363.1/mac/antora/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-10068)" }`
  - `message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-10068", text: "vkCmdDraw(): (set = 1, binding = 0) Index of 1024 used to index descriptor array of length 1024.\nStage = Fragment.  Fragment coord (x,y) = (1.5, 1.5). \nCommand buffer (0x7aa8b6c000)\n\tDraw Index 0\nShader Module (0x21f000000021f) (internal ID 2)\nSPIR-V Instruction: %66 = OpImageSampleImplicitLod %12 %65 %28 0\n(Unable to find shader source, build shader with debug info to get source information)\nThe Vulkan spec states: For each array of resources that is used by a bound shader, the indices used to access members of the array must be less than the descriptor count for the identified binding in the descriptor sets used by this command (https://vulkan.lunarg.com/doc/view/1.4.363.1/mac/antora/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-10068)" }`
  - `message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-10068", text: "vkCmdDraw(): (set = 1, binding = 0) Index of 1024 used to index descriptor array of length 1024.\nStage = Fragment.  Fragment coord (x,y) = (0.5, 2.5). \nCommand buffer (0x7aa8b6c000)\n\tDraw Index 0\nShader Module (0x21f000000021f) (internal ID 2)\nSPIR-V Instruction: %66 = OpImageSampleImplicitLod %12 %65 %28 0\n(Unable to find shader source, build shader with debug info to get source information)\nThe Vulkan spec states: For each array of resources that is used by a bound shader, the indices used to access members of the array must be less than the descriptor count for the identified binding in the descriptor sets used by this command (https://vulkan.lunarg.com/doc/view/1.4.363.1/mac/antora/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-10068)" }`
  - `message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-10068", text: "vkCmdDraw(): (set = 1, binding = 0) Index of 1024 used to index descriptor array of length 1024.\nStage = Fragment.  Fragment coord (x,y) = (1.5, 2.5). \nCommand buffer (0x7aa8b6c000)\n\tDraw Index 0\nShader Module (0x21f000000021f) (internal ID 2)\nSPIR-V Instruction: %66 = OpImageSampleImplicitLod %12 %65 %28 0\n(Unable to find shader source, build shader with debug info to get source information)\nThe Vulkan spec states: For each array of resources that is used by a bound shader, the indices used to access members of the array must be less than the descriptor count for the identified binding in the descriptor sets used by this command (https://vulkan.lunarg.com/doc/view/1.4.363.1/mac/antora/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-10068)" }`
  - `message: Message { source: Validation, severity: Error, id: "VUID-vkCmdDraw-None-10068", text: "vkCmdDraw(): (set = 1, binding = 0) Index of 1024 used to index descriptor array of length 1024.\nStage = Fragment.  Fragment coord (x,y) = (0.5, 3.5). \nCommand buffer (0x7aa8b6c000)\n\tDraw Index 0\nShader Module (0x21f000000021f) (internal ID 2)\nSPIR-V Instruction: %66 = OpImageSampleImplicitLod %12 %65 %28 0\n(Unable to find shader source, build shader with debug info to get source information)\nThe Vulkan spec states: For each array of resources that is used by a bound shader, the indices used to access members of the array must be less than the descriptor count for the identified binding in the descriptor sets used by this command (https://vulkan.lunarg.com/doc/view/1.4.363.1/mac/antora/spec/latest/chapters/drawing.html#VUID-vkCmdDraw-None-10068)" }`

## Other messages by source

| Source | Messages |
|---|---|
| `Validation`: the layer's, through the debug messenger | 0 |
| `Driver`: the driver's, through the debug messenger | 0 |
| The driver's or Metal's own log, on standard error | 0 |
