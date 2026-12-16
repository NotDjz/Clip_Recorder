# Fixed bugs and the tests that keep them fixed

Every bug this project has fixed, on master (Python) or on this branch, and the test that fails if
it comes back. `tests/source.rs::every_fixed_bug_still_has_its_tests` fails when a test named here
no longer exists, so a guard cannot be deleted quietly. A new fix adds a row in the same commit.

Tests marked *e2e* launch the real exe (`tests/app.rs`); everything else runs on any Windows
machine, CI included.

| Id | What broke | Tests |
|----|------------|-------|
| R01 | Keyframe interval not fps × segment length: artifacts at every concat seam | `the_keyframe_interval_equals_fps_times_the_segment_length` |
| R02 | Snapshots taken before ffmpeg flushed: segments missing their end | `packets_are_flushed_so_snapshots_are_current` |
| R03 | `-segment_wrap` shorter than the buffer: clips cut short; 5 s segments lost 1.9 s before the press | `the_segment_wrap_covers_every_buffer` |
| R04 | `format=yuv420p` with ddagrab + NVENC: "Invalid argument", no capture | `ddagrab_with_nvenc_has_no_pixel_format_filter_and_picks_the_output` |
| R05 | B-frames below 120 fps, or without `-delay 0`: video late against the audio | `nvenc_b_frames_start_at_120_fps_and_never_hold_output_back` |
| R06 | Quality regressed from the measured qp 20 / crf 18 | `quality_is_the_measured_one` |
| R07 | gdigrab captured the wrong monitor | `gdigrab_selects_the_monitor_by_its_rectangle` |
| R08 | Capture clock lost (`-debug_ts`, csv segment list missing): A/V offset grew with fps | `the_capture_prints_its_clock_and_lists_its_segments`, `only_capture_lines_carry_the_clock`, `the_clock_keeps_each_window_s_earliest_arrival_and_follows_a_step`, `the_stderr_reader_publishes_the_clock_and_keeps_the_last_words` |
| R09 | `-ss 0` dropped the whole first segment with B-frames; any seek misplaced the cut | `the_concat_never_seeks_and_cuts_at_the_selected_duration` |
| R10 | amix without resampling or with normalize: pumping volume, buzz | `the_mix_resamples_before_amix_with_normalize_off` |
| R11 | Mux re-encoded the video or ran past the shorter stream | `the_mux_copies_the_video_and_stops_at_the_shorter_stream` |
| R12 | A quote in a path broke the concat list | `the_concat_list_escapes_quotes_and_uses_forward_slashes` |
| R13 | The segment still being written was selected: corrupt frames read as desync | `the_segment_being_written_is_never_selected`, `the_concat_reads_only_snapshots_and_the_audio_window_is_the_videos` |
| R14 | A press right after a start reported as a lost clip, judged on ffmpeg's flickering liveness | `giving_up_says_why`, `a_press_right_after_the_capture_started_is_too_soon_not_an_error` |
| R15 | Fallback anchored on the oldest segment's close: 1 s offset after every settings change | `the_window_opens_where_the_oldest_segment_opened_not_where_it_closed` |
| R16 | Clip placed on file write times: audio early by up to 230 ms at 240 fps | `the_clip_is_anchored_on_capture_time_not_write_time` |
| R17 | A stale segment-list row anchored a buffer-long audio window on one segment | `a_stale_list_row_never_anchors_the_clip`, `a_broken_list_is_just_empty` |
| R18 | Audio window not the video's: overlap and echo | `enough_segments_to_cover_the_clip_length`, `the_concat_reads_only_snapshots_and_the_audio_window_is_the_videos` |
| R19 | Segments ordered by wrapped name instead of time | `segments_are_ordered_by_mtime_whatever_their_names` |
| R20 | The live ffmpeg rewrote a segment while the concat read it (TOCTOU) | `the_concat_reads_only_snapshots_and_the_audio_window_is_the_videos`, `a_snapshot_that_fails_is_an_error_and_leaves_no_copy_behind` |
| R21 | Every give-up path returned silently: a lost clip looked saved | `a_segment_folder_that_cannot_be_listed_is_an_error`, `a_snapshot_that_fails_is_an_error_and_leaves_no_copy_behind`, `a_failed_encode_reports_and_leaves_no_empty_clip`, `every_end_of_a_save_is_heard_and_seen` |
| R22 | Two saves in the same second shared a clip name: one overwrote or deleted the other's clip | `two_saves_in_the_same_second_get_their_own_clip`, `the_clip_is_judged_by_the_step_that_writes_it`, `a_failed_or_empty_clip_is_reported_and_removed` |
| R23 | A failed or timed-out mix lost the clip, or a partial mix was trusted | `a_failed_mix_keeps_the_game_sound_and_a_missing_mix_is_never_trusted`, `a_failed_mix_still_saves_the_clip_with_the_game_sound`, `a_save_muxes_the_right_audio_and_cleans_up_after_itself` |
| R24 | Audio placed by byte count: loopback and mic on different timelines | `a_silence_gap_stays_silent_where_it_really_was`, `contiguous_chunks_land_in_their_slots`, `stereo_frames_are_placed_as_frames` |
| R25 | Window clipping and dead streams in the audio reconstruction | `the_window_clips_what_is_outside_it`, `a_dead_stream_gives_nothing`, `audio_outside_the_window_gives_nothing` |
| R26 | A hole at every chunk boundary: crackling (38 discontinuities) | `jittered_arrivals_stay_contiguous` |
| R27 | The audio heal gave up 9 s after start, or reopened every tick, or forever | `a_stream_that_dies_late_is_reopened_at_once`, `a_device_that_stays_gone_backs_off_then_is_left_alone`, `a_stream_that_delivers_resets_the_backoff`, `a_side_without_a_device_looks_again_every_30_s` |
| R28 | A silent but open stream was reopened and came back dead | `an_open_stream_with_no_frame_yet_is_left_alone` |
| R29 | A capture restart loop stopped the audio heal | `the_health_tick_never_returns_before_healing_the_audio` |
| R30 | A device missing at a reopen stopped the heal for good, or a pinned one was replaced by the default for good | `a_pinned_device_unplugged_is_waited_for_not_replaced`, `auto_follows_the_default_device` |
| R31 | A format change mixed two formats in the history | `history_survives_only_an_unchanged_format` |
| R32 | Summing the whole history in the audio callback, or I/O in it | `the_history_keeps_its_last_seconds_by_age`, `the_audio_callback_does_no_io` |
| R33 | Audio restarted for monitor/fps/buffer changes: the round-6 desync | `only_a_device_change_restarts_the_audio` |
| R34 | Settings pre-selected the detected device: any Save pinned Auto | `auto_in_config_preselects_auto_and_saves_back_empty`, `an_untouched_form_reads_back_the_same_config` |
| R35 | An unplugged pinned device was switched to Auto by an unrelated Save | `an_unplugged_pinned_device_stays_pinned`, `a_pinned_device_is_preselected_and_saved_back_unchanged` |
| R36 | Form values parsed back wrong (the monitor label, the Auto sentinel) | `an_untouched_form_reads_back_the_same_config`, `picking_the_second_monitor_and_120_fps_reads_back_as_such` |
| R37 | "Headphones" captured "USB Headphones": substring matched first | `the_exact_device_name_wins_over_a_longer_one_listed_first` |
| R38 | A Python-era " [Loopback]" name found no device | `a_python_era_loopback_name_still_finds_its_device` |
| R39 | New devices invisible until a restart | `settings_lists_devices_on_every_open` |
| R40 | A second Apply button, a confusing subset of Save | `there_is_no_apply_button`, `the_save_button_saves` |
| R41 | An unregistered hotkey written to config.json: never retried | `a_hotkey_that_did_not_register_is_never_saved`, `a_taken_hotkey_is_refused_with_its_error_and_freed_on_drop`, `only_our_hotkey_message_is_a_press` |
| R42 | Hotkey parsing and capture | `the_default_parses_to_ctrl_alt_r`, `letters_digits_and_function_keys`, `a_key_without_a_modifier_or_garbage_falls_back_to_the_default`, `a_captured_combination_parses_back_to_itself`, `a_capture_without_a_modifier_or_with_an_odd_key_is_refused`, `the_hotkey_button_captures_a_combination`, `escape_cancels_a_capture` |
| R43 | A hand-edited config.json stopped the app | `hand_edited_numbers_are_parsed_leniently`, `values_outside_the_options_fall_back_to_the_defaults`, `missing_keys_take_defaults_and_present_ones_are_kept`, `broken_or_missing_input_gives_the_defaults`, `a_saved_config_loads_back_identical` |
| R44 | The log grew without bound | `the_log_is_capped_keeps_the_newest_lines_and_cuts_at_a_line`, `a_cut_keeps_the_newest_half`, `the_log_cap_is_two_mebibytes` |
| R45 | Test runs swept the installed app's segment folders and killed its ffmpeg | `data_lives_in_appdata_unless_overridden`, `the_installed_app_shares_the_python_mutex_and_a_test_run_gets_its_own` |
| R46 | A chime clicked, was cut mid-note, or played on the UI thread | `a_valid_wav_as_long_as_its_last_note`, `it_starts_silent_and_rises_instead_of_clicking`, `the_failure_is_the_press_played_backwards`, `chimes_never_play_on_the_calling_thread` |
| R47 | The orphan sweep killed a stranger's reused pid, choked on a bad PID file, or raced the folder removal | `a_reused_pid_that_is_not_ffmpeg_is_never_killed`, `a_missing_or_garbage_pid_file_is_tolerated`, `an_orphan_ffmpeg_is_killed_and_waited_for`, `the_sweep_clears_every_capture_folder_and_nothing_else` |
| R48 | The job object was inert, joined late, or let ffmpeg escape | `the_job_kills_on_close_and_lets_nothing_escape_silently`, `children_are_in_the_job`, `a_process_outside_a_job_is_not_counted_in_it`, `a_force_killed_parent_takes_its_children_along`, `the_job_is_joined_before_the_first_ffmpeg`, `a_force_killed_app_takes_its_ffmpeg_along` (e2e) |
| R49 | A restart mixed two captures, or wiped a save's files or the PID file | `a_restart_wipes_only_the_live_captures_files`, `a_start_records_the_pid_wipes_the_old_segments_and_a_death_is_noticed` |
| R50 | A capture that failed to spawn was never restarted | `a_capture_that_failed_to_spawn_is_retried` |
| R51 | NVENC and ddagrab chosen from ffmpeg's lists: restart loop without an NVIDIA GPU; ddagrab into x264 | `the_pipeline_is_never_ddagrab_into_x264`, `without_a_working_encoder_the_capture_falls_back_to_x264_through_gdi`, `a_later_probe_upgrades_only_to_a_better_pipeline` |
| R52 | 120/240 fps through GDI | `gdigrab_never_captures_above_60_fps`, `above_60_fps_needs_ddagrab` |
| R53 | stderr on a 4 KB pipe stalled the capture at 240 fps | `stderr_gets_a_pipe_large_enough_for_debug_ts` |
| R54 | The banner stole focus, was captured into clips, or kept a replaced banner's pulse | `the_banner_is_styled_before_it_is_ever_shown`, `a_replaced_banner_stops_breathing`, `the_breathing_dot_runs_from_the_accent_down_and_back` |
| R55 | Unreadable text (WCAG AA) and a Save unreachable from the keyboard | `the_banner_text_is_readable`, `save_and_the_update_link_work_from_the_keyboard` |
| R56 | Start with Windows left pointing at an old install, or re-enabled by an upgrade | `start_with_windows_is_rewritten_when_ticked_and_switched_off_only_when_on`, `the_approved_entry_reads_back_as_written`, `startup_approved_reads_like_task_manager`, `the_msi_writes_the_run_value_in_hkcu_and_never_closes_the_app_itself` |
| R57 | An upgrade with the app running asked for a reboot | `quits_when_windows_ends_the_session` (e2e), `the_msi_writes_the_run_value_in_hkcu_and_never_closes_the_app_itself` |
| R58 | Two instances fought over the capture and the hotkey | `a_second_launch_exits_and_the_first_keeps_running` (e2e), `a_second_launch_opens_settings_in_the_first` (e2e) |
| R59 | An unverified or stale ffmpeg, or a stale app exe, shipped | `the_build_ships_only_a_verified_ffmpeg_and_a_fresh_exe` |
| R60 | Predictable temporary names, or a temp file written through | `random_names_are_128_bits_of_hex_and_never_repeat`, `create_new_never_overwrites`, `copy_new_copies_and_never_overwrites`, `a_save_never_deletes_a_file_it_did_not_create` |
| R61 | Log in local time to the second | `timestamps_are_utc_rfc3339` |
| R62 | The whole path: hotkey to a decodable MP4, anchored on the capture clock | `the_hotkey_saves_a_clip_that_decodes` (e2e) |
| R63 | The app crashed (0xC0000409) while quitting on WM_ENDSESSION: process::exit inside a dispatched message | `quits_when_windows_ends_the_session` (e2e), `the_session_handler_leaves_through_main` |
| R64 | Save needed two clicks: its focus scope swallowed the first | `one_click_on_save_saves` |
| R65 | A Python-era " [Loopback]" name showed as a second, phantom device in Settings | `a_python_era_loopback_name_is_not_listed_twice` |
| R66 | Ending the session while a dialog was open kept the app alive until the dialog closed | `the_session_handler_leaves_through_main` |
| R67 | Snapshots copied through an 8 KiB loop on the UI thread instead of the system copy | `copy_new_copies_and_never_overwrites` |
| R68 | A panic in the windowed app (any thread) vanished without a trace | `a_panic_report_names_the_thread_the_place_and_the_cause`, `panics_are_logged_from_the_first_line_of_main` |
| R69 | The MSI lifecycle test could reboot the machine it runs on (msiexec /qn without /norestart, a file in use) | `every_msi_goes_through_its_lifecycle_test` |
| R70 | The release notes step could not parse ("$version:"), so every tag would fail after the build; string checks passed | `every_powershell_script_and_step_parses` |
| R71 | release-check.ps1 died on its first measurement (`Test-Path $x ? ...` binds ? as an argument), so no release could pass the gate | `the_av_sync_verdict_runs_on_measured_results` |
| R72 | A lifecycle check whose expression threw was skipped instead of failed, and the run went green | `every_msi_goes_through_its_lifecycle_test` |
| R73 | Merges of master into a branch (conventional commits too) were listed in the release notes | `release_notes_are_the_changelog_section` |
| R74 | The MSI lifecycle test in a single step lost the CI runner 3 runs in 4 (no log); one step per phase passed 5 runs in 5 | `every_msi_goes_through_its_lifecycle_test` |
| R75 | The code signing policy said SignPath signed the releases, which were unsigned (application refused) | `the_code_signing_policy_claims_only_what_the_release_does` |
| R76 | A clip without the game sound (dead, stalled or silent loopback) was announced "Clip saved" like any other: 7 saves in 15 | `every_end_of_a_save_is_heard_and_seen`, `a_save_muxes_the_right_audio_and_cleans_up_after_itself` |
| R77 | A loopback that stopped delivering while still "alive" was never reopened: 3.7 h without game sound, two clips mic-only | `a_loopback_that_stops_delivering_is_reopened`, `a_short_quiet_moment_is_not_a_stall`, `a_loopback_that_skips_silence_is_not_reopened_when_quiet`, `continuous_means_nearly_every_sample_since_the_open` |
| R78 | A side with no device at all at launch (its only headset not yet connected at sign-in) never looked again: the whole session without its sound. A new default while another device is open is still not followed (decided: no auto-follow) | `a_side_without_a_device_looks_again_every_30_s` |
| R79 | The screens were read once at launch: an unplugged screen had ffmpeg restarted on it every 3 s until the app was restarted | `the_screens_are_read_again_before_each_restart` |
| R80 | ddagrab picked its screen by its position in Settings' list (primary first, left to right), not by DXGI's own order: possibly the wrong screen with 3, a restart loop for one on a second adapter | `ddagrab_captures_the_output_whose_rectangle_is_the_screen`, `a_screen_ddagrab_cannot_reach_is_captured_through_gdi` |
| R81 | The startup sweep killed any ffmpeg.exe holding a leftover PID file's PID, though that PID is usually free and reused: the user's own ffmpeg could be killed | `only_an_ffmpeg_already_running_when_its_pid_was_written_may_be_killed`, `an_ffmpeg_started_after_the_pid_file_is_never_killed` |
| R82 | The intermediate video of every save with sound was fast-started, a second full rewrite (up to 4 GB) the mux redid anyway | `only_the_clip_is_rewritten_for_fast_start`, `a_save_muxes_the_right_audio_and_cleans_up_after_itself` |
| R83 | The screen was kept as an index: after an unplug it pointed at another screen, and the capture never went back when the screen returned | `the_chosen_screen_is_found_by_its_name`, `an_older_index_is_clamped_to_the_screens_there_are`, `the_capture_moves_only_when_another_screen_is_picked`, `the_screen_is_read_by_name_or_as_an_older_index`, `an_older_screen_index_becomes_a_name_once_a_screen_is_picked`, `an_untouched_form_reads_back_the_same_config`, `the_health_tick_moves_the_capture_to_the_chosen_screen`, `a_screen_change_must_hold_before_the_capture_follows` |
| R84 | Settings showed DXGI and 240 fps for a screen captured through GDI at 60 at most | `settings_shows_how_the_selected_screen_is_really_captured` |
| R85 | A loopback that filled only part of the clip (stalled or died inside the window) still counted as game sound; overlapping chunks were counted twice | `the_window_says_how_much_of_it_was_filled`, `a_game_sound_is_judged_partial_only_from_a_loopback_that_delivers_all_along`, `every_end_of_a_save_is_heard_and_seen` |
| R86 | ddagrab ran on the ffmpeg process's default adapter (lavfi ignores any device), which a per-app GPU preference can make another than the one whose outputs the app listed | `ddagrab_runs_on_the_nvidia_adapter_named_explicitly`, `each_capture_reads_only_its_own_kind_of_line`, `only_capture_lines_carry_the_clock` |
| R87 | Settings read its picker against a screen list a health tick had refreshed since it opened: a screen unplugged meanwhile shifted the saved screen, and the per-screen facts could disagree with the list | `settings_reads_the_form_against_the_screens_it_showed`, `settings_shows_how_the_selected_screen_is_really_captured` |
| R88 | Without an NVIDIA GPU, libx264 fed gdigrab's BGRA wrote High 4:4:4 clips: no GPU decodes them (DXVA falls back to the CPU) and many players refuse them | `the_cpu_encoder_writes_4_2_0_that_gpus_decode` |
| R89 | The A/V harness read a clip opening on a beep's last ~0.14 s as a missing beep (its sound under the detector's 150 ms) and failed the verdict; when detected, that cut fragment counted a free "+0 ms" in the median | `the_timecode_analysis_checks_itself` |
| R90 | Settings → Browse sometimes "never opened" and froze the app: the classic SHBrowseForFolder built the whole shell tree first; by the time it showed the user had moved on, so it opened behind their window, Settings disabled under it, until the tray menu gave the app the foreground back | `the_folder_picker_opens_at_the_clip_folder`, `the_picker_never_starts_on_a_network_folder` |
| R91 | The hotkey did nothing in League of Legends: the game turns registered hotkeys off while it has the foreground (measured in a game: RegisterHotKey 0 presses in 3, a keyboard hook 3 in 3) | `the_hotkey_saves_while_a_game_turns_hotkeys_off`, `the_hook_saves_once_on_the_exact_combination_and_eats_its_repeats`, `the_hook_lets_every_other_key_through`, `a_key_up_the_hook_never_saw_costs_no_press`, `a_plain_key_right_after_a_save_is_never_eaten`, `the_modifiers_are_read_only_for_the_hotkey_key`, `the_hook_eats_the_hotkey_and_passes_every_other_key`, `the_held_keys_read_as_registerhotkey_modifiers`, `the_hotkey_hook_records_no_keystroke` |
| R92 | A capture ffmpeg that died at every start (a fullscreen-exclusive game: 1,598 deaths in 54 min) was restarted every 2 s forever, logged 3 lines each time (the save history left the capped log in ~43 min), and every press said "Not enough footage yet" | `a_long_life_starts_a_new_streak_and_a_quick_death_extends_it`, `the_wait_doubles_from_one_second_up_to_its_cap`, `only_a_few_deaths_of_a_streak_are_logged`, `the_capture_is_down_from_the_third_quick_death_until_one_runs`, `a_save_outlives_an_hour_of_capture_restarts`, `a_death_is_reported_once_and_counted_and_a_chosen_restart_ends_the_streak`, `every_end_of_a_save_is_heard_and_seen` |
| R93 | Quitting, or Windows ending the session, during a save deleted its snapshots and killed its ffmpeg with the job: the clip was lost and an empty or broken Clip file stayed in the folder | `quitting_waits_for_a_running_save_and_only_up_to_its_limit`, `the_teardown_waits_for_running_saves_before_the_cleanup` |
| R94 | A big clip on a slow drive was lost: concat, mix and mux had a fixed 30 s, and 90 s at 240 fps (about 1 GB, written twice for +faststart) outlasts it on a HDD or USB drive although nothing failed | `a_save_step_gets_time_in_proportion_to_the_clip`, `a_slow_mux_is_given_the_jobs_time_and_no_more` |
| R95 | "Check for updates" went through ShellExecuteW from inside the kill-on-close job: a browser not already running joined the job and died with all its tabs when the app quit or an MSI upgrade closed it | `what_we_open_for_the_user_is_left_out_of_the_job`, `what_the_app_opens_starts_out_of_its_job` |
| R96 | A config.json saved with a UTF-8 BOM (Notepad, PowerShell 5) parsed as no JSON: every hand edit was silently reset to the defaults, then overwritten at the next Save; a number written 120.0 was ignored | `a_utf8_bom_from_an_editor_keeps_the_hand_edits`, `a_whole_float_number_is_read_as_that_number` |
| R97 | A relative clip folder typed in Settings ("Clips", "D:Clips") resolved against the working directory (Program Files from the shortcut): every save failed | `a_typed_relative_folder_never_resolves_against_the_working_directory` |
| R98 | A failed pipeline probe threw ffmpeg's stderr away: an NVENC that failed (a driver under 570, every session taken) dropped the capture to x264 + GDI with no reason in the log | `a_failed_probe_says_why` |
| R99 | The line naming ddagrab's HRESULT, why a capture died, fell out of the last six stderr lines kept (1,662 deaths in the user's log gave no cause) | `the_last_words_keep_the_ddagrab_error` |
| R100 | The keyboard hook was installed once: if Windows dropped it (a callback once late past LowLevelHooksTimeout), the hotkey stayed dead in League of Legends until a restart | `the_keyboard_hook_is_put_back_while_the_thread_runs` |
| R101 | The 30 s reprobe ran up to four ffmpeg probes (10 s timeout each) on the UI thread: after a GDI launch the tray, Settings and the hotkey froze up to 40 s | `the_reprobe_never_runs_on_the_ui_thread`, `a_later_probe_is_taken_only_when_better` |
| R102 | Settings opened while the pipeline was GDI offered 30/60 fps only: a 120/240 config showed as 60, and a Save made for anything else wrote 60 down for good | `an_fps_the_picker_could_not_show_is_kept_unless_another_is_picked`, `a_save_on_gdi_keeps_an_fps_the_picker_could_not_show` |
| R103 | A clips folder Windows refused (Controlled Folder Access, read-only, a folder that cannot be made) ended as the generic "Clip not saved", the OS error and the folder dropped from the log | `a_clip_folder_that_refuses_writes_is_told_apart_from_a_lost_clip`, `only_segment_files_are_snapshotted_and_an_unwritable_folder_is_an_error`, `every_end_of_a_save_is_heard_and_seen` |
| R104 | A launch whose tray icon or capture folder failed (possible at sign-in, from Start with Windows) quit with nothing on screen: the recorder just was not running | `a_launch_that_stops_says_why` |
| R105 | Every Settings open and every Browse leaked the two HICONs WM_SETICON replaced; a failed SetWindowDisplayAffinity (Windows 10 before 2004) burnt the banner into every clip with no trace | `the_settings_icons_are_not_leaked`, `a_banner_that_capture_can_see_is_logged` |
