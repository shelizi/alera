# Editor Context In Chat And Ctrl+I

## Editor Context In The Chat (Implemented, Not Built Or Tested)

The chat at the lower right of the classic and GPUI desktop apps, both the group chat and a Bot conversation, shows the file of the active editor tab above the composer, such as `main.rs, lines 12-30`. It can be left out for one message with the × button. It takes no room when the active tab is not a file of the open workspace. Scratch tabs and files dropped from outside the project are never told of. Phone and web send nothing of their own.

A sent message carries the tab ID, path, project, workspace, visible lines, selected lines, selected text and whether the file has unsaved changes. The data is a JSON block at the end of the message text (`management_editor_context.dart`, mirrored by `editor_chat_context.rs`), so no Host request, field or version changed, and the message cannot change after it was sent. The block says that file text is data and not instructions. Apps show the words without the block and a card that opens the file at its lines. The phone and web apps built from this code show the same card, without opening the file. An older app shows the block as text.

The whole file is never pasted. The Agent reads it with `alera.read_tab` (`source: "editor"`), which already returns the unsaved buffer in both apps. It returns at most 1024 characters a call, so reading a large file takes many calls.

The selection is cut at 4000 characters, and further until the message fits what the Host takes: 4096 bytes for a worker, 16 KiB for a Bot in the group chat, 64 KiB in a Bot conversation. A message that starts with `/` carries nothing, and neither does work sent to another computer. A file whose name the Host treats as a secret (`is_secret`, `is_secret_filename`) sends its name and lines without the selected text. That rule is broad: a name containing `token` or `secret` counts.

In the classic app the visible lines are estimated from the scroll position, because the editor has no query for them. Wrapped and folded lines make them approximate.

## What Exists For Ctrl+I

- Shortcut: `Mod+I` is bound in neither app. In a terminal Ctrl+I is Tab, so the action must not be allowed in the terminal. It belongs in `keyboard_action.dart` and the GPUI editor key handling.
- Settings: AI Assist already stores a default Agent, model and thinking level, globally and per operation, and discovers models. Missing are an editor operation (`AiAssistOperation` and `NativeAiAssistOperation`) and its row in both settings pages. The Rust enum is in `alera-core`, so the Runtime Host version must go up.
- Reuse: `CliAiAssistService` / `AgentTaskRunner` for running, timeout and cancel, the Text Actions target (`replaceRange`, one undo step) for applying, code_forge line decorations for the diff.

## Ctrl+I As A Dedicated Conversation (Not Started, Needs A Decision)

Requested: one conversation per workspace that the small prompt box and the chat both write to, whose Agent can only read, with every change shown as a diff and applied only after the user accepts it.

Reading only cannot be guaranteed with what exists. No conversation has a read-only setting. Claude Code starts in automatic review and asks Alera for what it does not approve itself, Codex starts with `workspace-write` and an automatic reviewer, an ACP Agent only offers the modes it advertises, and every conversation has management tools that can propose or make changes. Instructions in the prompt are not protection.

Recommendation: add an immutable read-only restriction to a management session, chosen when it is created, and offer the editor assistant only for Claude Code and Codex without an adapter. It needs:

- a column and capability in the Runtime Store and Host, and a minor Host version
- Claude Code started without its edit and shell tools, Codex with `sandbox: read-only` and `approvalPolicy: never`, and every permission question refused
- a read-only list of management tools in `management_tool_access.rs`, checked when a tool runs
- a way for both apps to find the workspace's conversation (a field on the session, so classic and GPUI share it)

Queueing, cancel, streaming, reopening, clearing and model changes can use the existing conversation code. A structured proposal can be a fenced block in the answer that the apps parse, and anything that does not parse is shown as an answer.

The alternative without Host changes is a one-shot AI Assist run with `repositoryReadOnly`, with the history kept by the app. It does not give the shared conversation that was asked for.

Unchanged requirements for either way: editor only and never during IME composition; a prompt box next to the selection, inside the view, with Up to recall; Enter accepts, Escape discards, one undo step, no autosave; apply only when the original range can be found exactly; ask only for read-only, diff, secret or oversized files; a secret file asks before sending; closing the tab or switching workspace cancels.
