# GPUI Right Sidebar As Its Own View

The right sidebar with Explorer, Search, References, Source Control, Pull Requests and Agent Context used to be built by the Workbench on every redraw, so a blinking cursor and each frame of terminal output also laid out the file tree and the changed files. The sidebar is now a view of its own. What it shows and does is unchanged. The first part of this work is described in `docs/gpui-status-bar-view-20261230.md`.

## What Changed

`RightSidebar` (`desktop_gpui/src/native_right_sidebar.rs`) is a GPUI entity with its own `Render`. The panels are in `native_right_sidebar/` and in the files that already had one. The Workbench draws the sidebar with `Entity::cached`, so its redraw reuses what the sidebar painted, with scroll positions, focus and the input method.

A redraw of the Workbench has two causes, and they now take two ways:

- A notification of the Workbench (`cx.notify()`) means that its state changed. The sidebar follows every one of them, so a panel cannot miss a change. This is the way for new code.
- `Workbench::redraw_outside_panels` draws the Workbench again without telling its observers. Only three callers use it: frames of plain terminal output, the blinking cursor and the spinners that the Workbench draws itself. It notifies `terminal_redraw`, an empty view inside the Workbench, because GPUI redraws every parent of a changed view. Whoever has to see terminal output from outside, such as a detached terminal window, observes `terminal_redraw` too.

Some things change without any notification: the width while the window is resized, the Agent Context of the focused tab and the age of a commit. These are `RightSidebarInputs`. The Workbench compares them each time it is drawn and draws the sidebar without the cache in the frame in which one differs. The age of a commit is brought up to date once a minute.

The Agent Context panel belongs to the sidebar: which texts are expanded, which summaries were asked for, and the answer to that. It starts over when another conversation is shown. A change there notifies the sidebar and no longer the Workbench.

The state of Explorer, Search, References, Source Control and Pull Requests stays in the Workbench. Commands, menus, dialogs, drag and drop, detached windows and the UI tools of MCP read and change it there, and a workspace switch resets it together with the rest. The sidebar enters the Workbench to build these panels. Code that runs there must not touch the `RightSidebar` entity, or GPUI panics.

## What To Expect

- Terminal output, a blinking cursor and a turning spinner outside the sidebar no longer build the sidebar.
- Every other change of the Workbench still builds it, as before. That includes typing in an input that the Workbench observes and dragging the edge of a sidebar.
- A change inside the sidebar still builds the Workbench, because GPUI redraws every parent of a changed view.

## How To Measure

The suite `terminal-perf` uses `native_render_metrics.rs`, needs no Host and touches no user data. `BEFORE` is commit `d5dfbf787`, which measures the sidebar but still builds it as a part of the Workbench. `AFTER` is the commit that adds this file. Build both with the same settings, close other builds, and run each three times in turn. Note the middle of the three values. The commands are those of `docs/gpui-status-bar-view-20261230.md`.

The first lines draw 60 frames one after another.

| Frames | Median ms before | Median ms after | Sidebar builds before | Sidebar builds after |
| --- | ---: | ---: | ---: | ---: |
| unchanged, cursor blink | not measured | not measured | not measured | not measured |
| workbench change | not in this commit | not measured | not in this commit | not measured |
| one-line | not measured | not measured | not measured | not measured |
| full-screen | not measured | not measured | not measured | not measured |
| quota update | not measured | not measured | not measured | not measured |
| no right panel | not measured | not measured | not measured | not measured |

The code should give 60 sidebar builds everywhere before. After, it should give 60 for `workbench change` and 0 for the others, apart from one or two in `no right panel`, where the panel closes, or when a new minute begins.

The lines that begin with `live` each run for five seconds. The runner itself draws the window about 12 times a second, also when idle, so compare each row with `idle` of the same run.

| Live | CPU % before | CPU % after | Sidebar builds/s before | Sidebar builds/s after |
| --- | ---: | ---: | ---: | ---: |
| idle | not measured | not measured | not measured | not measured |
| cursor blink (2 per second) | not measured | not measured | not measured | not measured |
| output | not measured | not measured | not measured | not measured |
| quota update (1 per second) | not measured | not measured | not measured | not measured |
| spinner | not measured | not measured | not measured | not measured |
| output+spinner | not measured | not measured | not measured | not measured |

The terminal grid is not split off yet. That is decided when both tables have numbers.

## Checks Before Merging

- Run the suites `right-sidebar`, `status-bar`, `terminal-perf`, `terminal-latency` and the Explorer and Git suites. `right-sidebar` checks that a redraw for the terminal does not build the sidebar, and that a notification, another panel and another width reach it.
- In the app, while a terminal prints without a pause: scroll the file tree, select several files with Ctrl and Shift, rename one, drag one into the terminal and into another folder, and open its context menu. Type Chinese with an input method into the Explorer filter, the search field and the commit message. The candidate window has to stay at the cursor.
- Switch between all six panels, close and open the sidebar, drag its edge, resize and maximize the window, and switch the workspace, the focused Agent tab and the language.
- In Agent Context, expand a text, generate a summary, and switch to another Agent tab and back: the panel starts over.
- Stage, commit, compare a branch and load more history. Spinners in the sidebar and in the tabs keep turning.
- Move a terminal into a window of its own: output and the cursor go on there.
