# Model Menu Of Agent Terminals

The apps read and switch the model and thinking level of an Agent Terminal through `terminalModel.{get,switch,cancel}` (`mobile.terminalModel.*` for phones and browsers). The Host does the work in `terminal_model_menu.rs`. A switch waits while the Agent works, while somebody types, and while a question or menu is open. It also waits while the input holds text or cannot be read; the latter is sent as `inputNotEmpty` with `inputUnreadable`, so an older app still asks to clear the input.

## Two Ways To Switch

- Claude Code, Grok, Copilot and Pi take a command such as `/model opus`.
- Codex, Antigravity and Devin have a menu on the screen. The Host opens it with `/model`, moves through it one key at a time and confirms once for model and thinking level together (`terminal_model_picker_run.rs`).

## What Counts On The Screen

`terminal_model_picker.rs` reads only the block between the title of the menu and its key help, and only while no input is drawn below it. Earlier messages, an empty input and numbered lists of an answer are not rows. The recorded layouts are Antigravity 1.6.4, Codex of 2026-12-31 and Devin 3000.18.13. A new layout MUST come from a recorded screen.

- Antigravity has one row per model and a slider for the level. Its CLI lists each level as a model of its own, so `terminal_model_choices.rs` joins them and still accepts the old names from an app that was not updated.
- Codex shows the levels on a second page, and Max and Ultra behind "More reasoning…". A question it may ask afterwards, such as where the choice applies in Plan mode, is not answered.
- Devin is searched by the name of the family. Fast Mode and Priority must be what they were, and a choice that was listed as free must still be free. Variants with Priority, Lightning or Fast are not offered. Enter also saves the choice for new conversations, as its own documentation says.

## Rules

- Enter is pressed only on the requested row and level, and only after the same screen was seen twice.
- Without a requested level the present one stays. When it cannot be read or the model does not have it, the switch is refused.
- Every end leaves the menu closed. `lastResult.unchanged` says that nothing was confirmed. The sentences in `terminal_model_picker_steps.rs` are keys of the shared translations.
- The present setting comes from the status row below the input, then from the last switch, then from the history of the Agent, which learns of a change only with the next turn.
- `cost`, `paid` and `unchanged` are additive.
- An open model menu is no question about permission for `alera.send_agent_keys`. On a model of Devin that is not free only Esc or Ctrl+C is allowed.
