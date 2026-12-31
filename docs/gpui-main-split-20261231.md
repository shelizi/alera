# Splitting The GPUI Main File

`desktop_gpui/src/main.rs` has 19,010 lines and is the file most GPUI work collides in: 45 commits touched it on December 30 and 31 alone. This plan moves its code by feature into files of their own, without changing what it does. It is planned for 1.34 and starts when the integration of 1.33 has reported. Nothing has been moved yet.

All numbers are from commit `fd930c832`. They were taken by a rehearsal that split the file outside the repository. Nothing was compiled.

## What Is In The File

| Part | Lines | Share |
| --- | ---: | ---: |
| `mod` and `use` | 360 | 2% |
| Actions, menu and drag types, small functions, 7 tests | 686 | 4% |
| `struct Workbench` with 576 fields | 688 | 4% |
| `impl Workbench` with 277 methods | 13,607 | 72% |
| `impl Render for Workbench`, one function | 2,265 | 12% |
| `main()` with the Windows identity and the startup trace | 494 | 3% |
| `WorkbenchStart` and `workbench_state`, which fills every field | 906 | 5% |

The methods by feature, as this plan groups them:

| Feature | Lines | Leans on |
| --- | ---: | --- |
| Mixed tabs, panes and their saved layout | 2,258 | editors, Host terminals |
| Host terminals: create, list, attach, close | 1,338 | mixed tabs, polling |
| Terminal input: pointer, selection, keys, size | 1,399 | almost nothing else |
| Terminal output: stream, polling, inner split | 1,118 | Host terminals, Agent Hooks |
| Git actions, menus and commit message | 1,111 | Git refresh, compared files |
| Git history and compared files | 1,056 | workspace switch |
| Editors in panes, scratch tabs, saving | 1,030 | mixed tabs |
| Explorer | 1,001 | editors, Git refresh |
| Git selection, clipboard, refresh, original tabs | 937 | editors, search |
| Search and text references | 894 | editors, Explorer |
| Workspace switch, projects, worktrees | 696 | every feature, because it resets them |
| MCP requests | 664 | Host terminals, editors |
| Agent Hooks and notifications | 450 | mixed tabs, Host terminals |
| Settings, sidebar layout, review page, dashboards | 305 | almost nothing else |

The features call each other in circles, for example editors and mixed tabs. That does not stop a move, because every method stays a method of the same `Workbench`. It does stop a feature from becoming independent, see "What Needs Another Structure".

## Rules For Every Batch

- One feature, one commit, only a move. No rename, no reformatting, no fix on the way. `main.rs` is not clean for `rustfmt` in 26 places, so do not run it on the file. A signature that `pub(super)` makes too long may be wrapped by hand.
- The new files are modules directly below `main.rs`, like the existing `native_*.rs`. They begin with `use super::*;`, which also brings the private imports of `main.rs`, so its `use` lines stay as they are. `cargo check` tells when one is no longer needed.
- `struct Workbench` stays in `main.rs`. Its private fields can be read by every module below it. In a file of its own, all 576 fields would need `pub(super)`.
- A moved method gets `pub(super)` when anything outside its new file calls it, and stays private otherwise. A method in `main.rs` can already be called from every module, so `pub(super)` never opens more than today.
- A moved type gets `pub(super)`, also on the fields and methods used outside, and `main.rs` gets one `use native_x::Type;`, so that other files still find it through `use super::*`.
- An empty `impl Workbench {}` is removed with the batch that empties it.
- New files instead of existing ones: the existing files that fit by subject are already large or import names of their own, which could change what a moved name means. Only new code that belongs to a subject should go to the existing file.

## Order

Little risk and many lines come first. `pub(super)` counts the methods that need it. The trial found the callers by name, so the real number can be slightly lower.

| Batch | Feature | Files | Lines | Methods | `pub(super)` | Collides with |
| ---: | --- | ---: | ---: | ---: | ---: | --- |
| 0 | Prepare the tests that read `main.rs` | 1 | small | - | - | nothing |
| 1 | Render of the Workbench | 1 | 2,269 | 1 item | 0 | projects sidebar branch, 1 line |
| 2 | First state of the Workbench | 1 | 911 | 2 items | 2 and the 16 fields of `WorkbenchStart` | projects sidebar branch, 5 lines |
| 3 | MCP requests | 1 | 664 | 10 | 3 | nothing known |
| 4 | Terminal input | 4 | 1,399 | 32 | 29 | nothing known |
| 5 | Git history and compared files | 2 | 1,056 | 25 | 19 | nothing known |
| 6 | Git actions and commit message | 2 | 1,111 | 6 | 6 and 2 types | nothing known |
| 7 | Git selection, refresh, original tabs | 3 | 937 | 29 | 22 and 1 type | nothing known |
| 8 | Explorer | 2 | 1,001 | 33 | 32 and 3 types | nothing known |
| 9 | Search and text references | 2 | 894 | 25 | 21 | nothing known |
| 10 | Mixed tabs and pane layout | 3 | 2,258 | 26 | 22 and 4 types | nothing known |
| 11 | Editors | 2 | 1,030 | 26 | 23 | nothing known |
| 12 | Host terminals | 2 | 1,338 | 25 | 22 | nothing known |
| 13 | Terminal output | 2 | 1,118 | 8 | 8 | nothing known |
| 14 | Agent Hooks and notifications | 1 | 450 | 6 | 5 | nothing known |
| 15 | Workspace switch | 1 | 696 | 13 | 11 | nothing known |
| 16 | Settings, review page, dashboards | 3 | 305 | 13 | 11 | nothing known |

Each batch stands alone, so the work can stop after any of them. Batches 1 to 4 already take out 5,243 lines, more than a quarter. Batches 10 to 15 hold the code in which a mistake costs the most, such as lost tabs or a second PTY, which is why they come last although they are not harder to move.

### What Moves Where

"a to b" means every method from a to b in the order of `main.rs` at `fd930c832`. A method that 1.33 adds in between moves along with its neighbours.

| Batch | New file | Content |
| ---: | --- | --- |
| 1 | `native_workbench_view.rs` | `impl Render for Workbench` |
| 2 | `native_workbench_state.rs` | `WorkbenchStart`, `workbench_state` |
| 3 | `native_mcp_requests_ui.rs` | `connect_mcp_ui_bridge` to `refresh_mcp_host_workspaces`, `apply_native_mcp_setting`, `apply_native_mcp_action` to `poll_native_mcp_commands` |
| 4 | `native_terminal_pointer_ui.rs` | `terminal_index_in_pane` to `terminal_pointer_release` |
| 4 | `native_terminal_selection_ui.rs` | `begin_terminal_line_selection` to `copy_terminal_text_for_pane` |
| 4 | `native_terminal_keys_ui.rs` | `clear_terminal_text_inputs`, `enqueue_terminal_text` to `flush_terminal_key_queue` |
| 4 | `native_terminal_resize_ui.rs` | `resize_terminal` to `observe_auto_terminal_viewports` |
| 5 | `native_git_graph_history.rs` | `git_history_scope_for`, `refresh_git_history` to `open_scoped_git_history` |
| 5 | `native_git_compared_files_ui.rs` | `open_graph_branch_worktree` to `preview_git_graph_selection` |
| 6 | `native_git_actions_ui.rs` | `GitUiAction`, `GitSourceControlMenuAction`, `git_bulk_menu_paths`, `reset_deleted_graph_ref`, `should_clear_git_commit_input` and the tests beside them, `run_git_source_control_menu_action` to `run_git_action` |
| 6 | `native_git_commit_message_ui.rs` | `cancel_ai_commit_generation` to `prepare_staged_ai_prompt` |
| 7 | `native_git_changes_selection_ui.rs` | `GitChangeMenuAction`, `clear_git_change_selection` to `run_git_change_menu_action`, `git_copy_files_action` to `git_paste_files_action` |
| 7 | `native_git_refresh.rs` | `start_git_watch` to `keep_workspace_changes`, `spawn_git_line_stats` to `spawn_git_metadata` |
| 7 | `native_git_original_tabs_ui.rs` | `open_git_original_tab` to `close_git_original_tab` |
| 8 | `native_explorer_open_ui.rs` | `select_explorer_row` to `open_default_workspace_file` |
| 8 | `native_explorer_actions_ui.rs` | `ExplorerAction`, `ExplorerMenuAction`, `ExplorerContextMenu`, `refresh_project_tree` to `run_explorer_menu_action`, `explorer_copy_action`, `explorer_cut_action` to `toggle_file_search_action`, `toggle_file_search` to `ensure_file_index` |
| 9 | `native_content_search_ui.rs` | `open_content_search_panel`, `clear_content_search_matches`, `refresh_content_search_options` to `open_content_search_hit_with_mode`, `open_checked_search_hit` to `open_checked_search_hit_with_mode`, `toggle_content_search_action` to `run_content_search_action` |
| 9 | `native_text_references_ui.rs` | `find_text_references_action`, `open_references_panel`, `find_text_references`, `clear_reference_search_matches` to `clear_text_references`, `open_reference_hit` to `open_reference_hit_with_mode` |
| 10 | `native_pane_layout_restore.rs` | `valid_editor_layout_key` to `apply_restored_mixed_panes` |
| 10 | `native_mixed_tabs_ui.rs` | `TerminalTabDrag`, `TerminalTabDragPreview`, `MixedTabDrag`, `render_mixed_tab_chip` to `focus_mixed_terminal_pane` |
| 10 | `native_mixed_tab_actions_ui.rs` | `MixedContextAction`, `review_and_close_tabs` to `apply_mixed_tab_context` |
| 11 | `native_editor_panes_ui.rs` | `editor_for_pane` to `install_secondary_editor` |
| 11 | `native_editor_files_ui.rs` | `editor_dirty` to `persist_session` |
| 12 | `native_host_terminal_create.rs` | `refresh_installed_agent_clis` to `cancel_host_terminal_confirmation` |
| 12 | `native_host_terminal_sessions.rs` | `terminal_handoff_busy` to `allow_terminal_handoff`, `save_terminal_layout` to `restore_terminal_layout_from_host`, `refresh_terminals` to `select_terminal` |
| 13 | `native_terminal_stream_pump.rs` | `pump_native_terminal_stream` to `terminal_view_in_front` |
| 13 | `native_terminal_polling.rs` | `refresh_terminal_output`, `toggle_terminal_split` to `refresh_terminal_split_output`, `start_terminal_polling` |
| 14 | `native_agent_hook_status.rs` | `refresh_agent_hook_switches` to `activate_agent_target` |
| 15 | `native_workspace_switch.rs` | `pin_current_project` to `pick_workspace` |
| 16 | `native_saved_settings_ui.rs` | `sidebar_layout_snapshot` to `install_native_settings`, `change_native_setting` |
| 16 | `native_review_page_ui.rs` | `discover_review_url_in_background` to `open_pull_requests_in_browser` |
| 16 | `native_agent_dashboard_ui.rs` | `open_global_agent_history_action`, `open_agent_context_panel` to `open_global_agent_history` |

Some of these files are longer than the advised 500 lines: the Render with one function of over 2,260 lines, `native_git_actions_ui.rs` (968), `native_mixed_tabs_ui.rs` (924) and `native_workbench_state.rs` (911), and thirteen others between 535 and 759. Splitting them further means splitting functions or features and comes later.

### Batch 0: Tests That Read The Source

31 unit tests and one integration test read `main.rs` with `include_str!` and look for pieces of code. After a move, the ones that look for something would fail. The ones that make sure that something is absent would pass without looking at the moved code, which is worse.

Add `workbench_sources.rs`, a test-only module with one constant that joins `main.rs` and the split files with `concat!(include_str!(..), ..)`, and let these tests read it. `lib.rs` and `main.rs` both declare it, because the tests are in both, and the integration test includes it with `#[path]`. Each batch adds its new files to the list. The marker that begins such a region occurs only once in `main.rs`, and both ends of each region stay in one file with their order, so the joined text gives the same regions. The tests are in `visual_tokens.rs`, `native_i18n.rs`, `native_shortcut_catalog.rs`, `git_graph_render.rs`, `native_agent_context_ui.rs`, `native_workspace_leaving_ui.rs` and `tests/status_branch_creation.rs`.

`actual_status_picker_only_opens_this_form_in_status_switch_mode` in `tests/status_branch_creation.rs` must already fail today: since `8fe02458f` the status bar opens that popover from `native_status_bar.rs`, and the test still looks in `main.rs`. PR checks compile this test but do not run it. Batch 0 should point it to the right file.

## Other Branches

- `refactor/gpui-terminal-grid-view-20261231` (projects sidebar cache) changes 9 lines of `main.rs`: one `mod`, one field, one line in Render and five in `workbench_state`. Decide about it before batch 1, and merge it first if it is wanted. Merged later, the six lines in Render and `workbench_state` have to be put into the new files by hand.
- `feat/gpui-native-pr-parity-20261215` and `feat/gpui-editor-markdown-parity-20261225` each have one unmerged commit that touches Render, startup and methods. Both start from an old `main.rs`, and parts of them are already in the current code in another form. Do not wait for them.
- `fix/gpui-worktree-switch-on-main-20261225` has one unmerged commit too, but 28 of the 30 longer lines it adds are already in the current file.
- No other branch with a commit since December 15 that is not merged changes `main.rs`. Older branches were not looked at.
- Codex 1 is changing the same file during the integration. Start only from its last commit, count again, and do the batches one after another without other GPUI work in between. The most expensive case is a branch that changes a method in `main.rs` while it moves: Git reports a conflict there, and the change has to be put into the new file by hand.
- Plain `git blame` stops at the move. `git blame -C -C` goes on to the older history of a moved line.

## Proving That A Batch Only Moves

```
python desktop_gpui/tool/check_moved_code.py --expect desktop_gpui/src/workbench_sources.rs
python desktop_gpui/tool/check_moved_code.py --base <before> --head <after>
```

The first form compares `HEAD` with the working tree, before the commit. The tool splits the changed files into items (functions, methods, types, tests, each with its comments and attributes) and requires the same items on both sides. Only the file, the indentation, the visibility and a last comma in a wrapped signature may differ. A changed string, comment, attribute, `cfg` of an `impl`, or two swapped lines are failures, as are a lost and a doubled item, and any changed file that is not named with `--expect`. It prints how many items went where, and lists changed `use` and `mod` lines and `super::` paths in moved code for review.

This is stricter than comparing lines, which would accept lines in another order. In the rehearsal all 306 items passed, and one `!` added to a condition was found. It takes about four seconds. Its own tests run with `python -m unittest discover -s desktop_gpui/tool -p test_check_moved_code.py`.

It cannot see a missing import, a method that is not visible enough, or a name that means something else in the new file. For that, every batch needs `cargo check --all-targets`. After the last batch, run the library and binary tests and the smoke suites once.

## What Is Left

After batch 16, `main.rs` has about 1,770 lines: the fields of the Workbench (688), `main()` (460), `mod` and `use` (about 400), the actions and what is used everywhere.

## Compile Time

Not measured. From how the compiler works, expect little.

- The crate stays one crate, so a change in any of these files still compiles the same crate and links the same program.
- With incremental builds, which local debug builds use, the compiler checks single functions, not files.
- Machine code is made in units, one or two for each module. But [the compiler puts a method into the unit of its type](https://github.com/rust-lang/rust/blob/1.98.0/compiler/rustc_monomorphize/src/partitioning.rs), not of its file. All methods of `Workbench` stay in the unit of `main.rs`, as do those in the `native_*.rs` files today. Only closures and free functions go with their file. GPUI code has many closures, so some gain is likely.
- A line added near the top of `main.rs` moves the line numbers of everything below, and those are part of the debug information. In smaller files this reaches less code.
- Release builds are not incremental, so expect no difference.

The real gain of this split is fewer conflicts and code that can be found and read. To measure, note the middle of three `cargo build` runs after changing one text in `flush_terminal_key_queue`, and three after adding a line at its top, before batch 1 and after batch 16, with the same target folder and no other build running.

## What Needs Another Structure

None of this belongs into a batch above. Each needs its own decision, commit and tests.

| Change | Gain | Risk |
| --- | --- | --- |
| Group fields into a state for each feature, such as terminal input, Git, search and Explorer, with the methods on that type | The struct gets readable, features can be tested alone, and their code gets compile units of its own. This is the step that can shorten builds | Middle. Many callers change, and a workspace switch must still reset everything |
| Split Render into one function for each area: tab strips, primary pane, secondary pane, overlays | The longest function gets readable | Middle to high. About 140 local values are shared, and the order of painting, focus and the place of the input method depend on it |
| Give the terminal area a view of its own | Less drawing work, like the two sidebars and the status bar | High, and only worth it when the measurements of the terminal redraw ask for it |
| Split `workbench_state` by feature | Follows by itself from the first row | Low after the first row, not useful before it |
| Take the smoke runner and the window events out of `main()` | `main()` shrinks to about 200 lines | Low. The closures share many values with `cfg` |
| Move logic without GPUI into the library, such as `git_bulk_menu_paths` | It can be tested without the UI and is not compiled again with it | Low, but only a few hundred lines |

After this split, start with terminal input as the first state of its own: it is the group that leans on the others the least.
