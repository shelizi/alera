# Editor Context In Chat And Ctrl+I

## Editor Context In The Chat (Classic And GPUI, Not Built Or Tested)

The chat at the lower right, both the group chat and a Bot conversation, shows the file of the active editor tab above the composer, such as `main.rs, lines 12-30`. It can be left out with the × button until the next message or until another tab is in front. It takes no room when the active tab is not a file of the open workspace. Scratch tabs and files dropped from outside the project are never told of. Phone and web send nothing of their own.

A sent message carries the tab ID, path, project, workspace, visible lines, selected lines, selected text, ten lines before and after it (or around the cursor), and whether the file has unsaved changes. With unsaved changes it also carries the current text of the file, once per conversation as long as it stays the same (`contentState` is `full`, `unchanged`, or `around` when only a part fits). A file without unsaved changes is read from disk by the Agent. `alera.read_tab` stays available.

The data is a JSON block at the end of the message text (`management_editor_context.dart`, mirrored by `editor_chat_context.rs`), with `<` escaped, so no Host request, field or version changed. The block says that file text is data and not instructions. Apps show the words without the block and a card that opens the file at its lines. An older app shows the block as text.

The whole message is cut to what the Host takes: 4096 bytes for a running Agent (minus room for the paths of attached files), 16 KiB for a Bot in the group chat, 64 KiB in a Bot conversation. The file text gives way first, then the selection. If nothing fits, the label says that the last message was too long to take it. A message that starts with `/` carries nothing, and neither does work sent to another computer. A file whose name the Host treats as a secret sends no text of it unless the user presses Attach Anyway, which holds for one message.

In the classic app the visible lines are estimated from the scroll position. GPUI reads the editor again at the moment of sending and keeps the earlier label while an input method composes.

## Editor Assistant And Ctrl+I (Classic Only So Far, Not Built Or Tested)

The editor assistant is an ordinary management conversation with the same permissions, tools and approvals as any other. No Host change tells it apart: its ID is a UUID v5 (URL namespace) of `alera:editor-assistant:<workspaceId>:<n>`, the first one that is not archived. Archiving it starts an empty one. Choosing another Agent archives it and starts the next.

`Mod+I` (Ask AI, rebindable, never in a terminal) and the editor context menu open a box at the upper right of the editor. Requests run one at a time, further ones are listed and can be cancelled, and closing the box does not stop them. Closing the tab or leaving the workspace does. Open in Chat shows the conversation.

A change is an agreement in the prompt, not a permission limit: the Agent is asked to answer with a fenced block tagged `alera-edit:<id>` and not to edit that file itself. The editor shows the removed and added lines. Enter accepts, Escape discards, typing again asks again. Accepting applies only when the original text is still where it was, or occurs exactly once elsewhere (an insertion requires an unchanged file), as one undo step and without saving. A file in large-file mode can only be asked about. An answer to a message sent from the chat shows Review Change while the file's tab is open. If the Agent writes the file anyway, the editor's handling of external changes applies, which never replaces unsaved text.

The model and thinking level come from the Editor Assistant row of AI Assist, which inherits the global Agent. The box can use another model for one request.

Not done: the GPUI prompt box, shortcut, context menu entry, difference view and Review Change (GPUI only has the setting and the chat context); the difference is a list in the box, not drawn inside the text; the box does not follow the cursor.

## Integration Steps

- Run `dart run build_runner build` once: `KeyboardActionId.editorAssist` and `AiAssistOperation.editorAssist` were added without regenerating their mappers, and the classic app does not compile before that.
- The Runtime Host version is 1.34.0 (`alera-core` gained the AI Assist operation).
