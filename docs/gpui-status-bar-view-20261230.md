# GPUI Status Bar As A View Of Its Own

First part of item 9 in `docs/refactor/inventory-20261229.md`. The right sidebar and the terminal grid are not part of it.

**Nothing here was compiled, run or measured yet.** The tables below are empty on purpose.

## What Changed

`StatusBar` (`desktop_gpui/src/native_status_bar.rs`) is a GPUI entity with its own `Render`. It owns the quota snapshots, panels and refreshes, the resource readings with their panel, and the state of the Runtime chip with its actions. Changes to these notify the bar and no longer the Workbench.

These stay in the Workbench because other screens use them too, and reach the bar as `StatusBarInputs`: the language, pinned quotas, the branch, Keep Alive and the state of the Bots panel. The Workbench compares them after every notification and once more while it is drawn, and changes the bar only when one differs. The branch list also stays, because it shares its state with the branch dialogs. The Workbench builds that chip, but inside the bar.

The Workbench draws the bar with `Entity::cached`, so its redraw reuses what the bar painted. While a panel or hover card of the bar is open, it is drawn without the cache as before, because these show live terminals and times that count down.

Neither side may update the other during its own update, or GPUI panics. Use `StatusBar::update_workbench` and the methods of the Workbench in `native_status_bar.rs`, which wait until the update has ended.

## What To Expect

- Terminal output, a blinking cursor and other redraws of the Workbench no longer build the bar.
- A change of the bar still builds the Workbench. GPUI 0.3.11 marks every parent of a changed view for a redraw (`Window::mark_view_dirty`), so a quota update or a turning refresh icon costs about as much as before. This ends only when the other large parts are cached views too, or when the bar is no longer a child of the Workbench.

## How To Measure

The suite `terminal-perf` uses `native_render_metrics.rs`, needs no Host and touches no user data. `BEFORE` is commit `693cb39c4`, which has the measuring steps and the old status bar. `AFTER` is the commit that adds this file. Build both with the same settings, close other builds, and run each three times in turn, so that a busy computer affects both. Note the middle of the three values.

In each of the two checkouts, after preparing the build storage as described in `AGENTS.md`:

```powershell
cargo build --manifest-path desktop_gpui/Cargo.toml --locked --features workbench-graph-smoke
$env:ALERA_GPUI_WORKBENCH_GRAPH_SMOKE = '1'
$env:ALERA_GPUI_GRAPH_SMOKE_SUITE = 'terminal-perf'
$env:ALERA_GPUI_GRAPH_SMOKE_SHOW = '1'
& "$env:CARGO_TARGET_DIR\debug\alera-gpui-desktop.exe" | Select-String TERMINAL_PERF
```

The feature works only in a debug build, so compare the two commits with each other and do not read the times as those of a release. Keep the window uncovered and do not touch it. Without `ALERA_GPUI_GRAPH_SMOKE_SHOW` the window stays hidden: the first table is still valid, the second is not.

The first lines draw 60 frames one after another. `unchanged` is also what one blink of the cursor costs, because a blink only asks the Workbench to redraw.

| Frames | Median ms before | Median ms after | Bar builds before | Bar builds after |
| --- | ---: | ---: | ---: | ---: |
| unchanged, cursor blink | not measured | not measured | not measured | not measured |
| one-line | not measured | not measured | not measured | not measured |
| full-screen | not measured | not measured | not measured | not measured |
| quota update | not measured | not measured | not measured | not measured |

The code should give 60 bar builds everywhere before, and 0 after except for `quota update`, which stays at 60.

The lines that begin with `live` each run for five seconds. The runner itself draws the window about 12 times a second, also when idle, so compare each row with `idle` of the same run.

| Live | CPU % before | CPU % after | Workbench builds/s before | Workbench builds/s after | Bar builds/s before | Bar builds/s after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| idle | not measured | not measured | not measured | not measured | not measured | not measured |
| cursor blink (2 per second) | not measured | not measured | not measured | not measured | not measured | not measured |
| output | not measured | not measured | not measured | not measured | not measured | not measured |
| quota update (1 per second) | not measured | not measured | not measured | not measured | not measured | not measured |
| spinner | not measured | not measured | not measured | not measured | not measured | not measured |

## Checks Before Merging

- Run the suites `status-bar`, `resource-manager` and `terminal-perf` with the build above. `status-bar` checks that a redraw of the Workbench does not build the bar, that new quotas, the branch and Keep Alive reach it, and that an open panel stays live.
- In the app: hover and click each chip, pin and unpin a quota in the panel and in Settings, switch a branch, open a saved terminal from the Resource Manager, start, stop and update the Runtime, toggle Keep Alive, and open and close the Bots panel. Change the language and the width of the window.
