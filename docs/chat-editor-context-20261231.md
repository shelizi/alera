# Editor Context In Chat And Ctrl+I

## Editor Context In The Chat (Classic And GPUI, Not Built Or Tested)

The chat at the lower right, both the group chat and a Bot conversation, shows the file of the active editor tab above the composer, such as `main.rs, lines 12-30`. It can be left out with the × button until the next message or until another tab is in front. It takes no room when the active tab is not a file of the open workspace. Scratch tabs and files dropped from outside the project are never told of. Phone and web send nothing of their own.

A sent message carries the tab ID, path, project, workspace, visible lines, selected lines, selected text, ten lines before and after it (or around the cursor), and whether the file has unsaved changes. With unsaved changes it also carries the current text of the file, once per conversation as long as it stays the same (`contentState` is `full`, `unchanged`, or `around` when only a part fits). A file without unsaved changes is read from disk by the Agent. `alera.read_tab` stays available.

The data is a JSON block at the end of the message text (`management_editor_context.dart`, mirrored by `editor_chat_context.rs`), with `<` escaped, so no Host request, field or version changed. The block says that file text is data and not instructions. Apps show the words without the block and a card that opens the file at its lines. An older app shows the block as text.

The whole message is cut to what the Host takes: 4096 bytes for a running Agent (minus room for the paths of attached files), 16 KiB for a Bot in the group chat, 64 KiB in a Bot conversation. The file text gives way first, then the selection. If nothing fits, the label says that the last message was too long to take it. A message that starts with `/` carries nothing, and neither does work sent to another computer. A file whose name the Host treats as a secret sends no text of it unless the user presses Attach Anyway, which holds for one message.

In the classic app the visible lines are estimated from the scroll position. GPUI reads the editor again at the moment of sending and keeps the earlier label while an input method composes.

## Editor Assistant And Ctrl+I: Rules Shared By Both Apps

Classic and GPUI follow these rules exactly. The test data in `packages/alera_management/test/fixtures/editor_assist/` belongs to them and both apps' tests read the same files.

All offsets in these rules and files are UTF-16 code units. Each app converts at the boundary of its editor: the Classic editor counts Unicode scalar values and GPUI counts bytes.

### Conversation

The editor assistant is an ordinary management conversation with the same tools as any other. By default it acts without asking, see Acting Without Asking. Its ID is the UUID v5 (URL namespace) of `alera:editor-assistant:<workspaceId>:<n>` for the first `n` from 0 that is not archived (`conversation_ids.json`). It is titled `Editor Assistant - <workspace name>` in the app's language and created with the chosen Agent and the MCP default of the management preferences. When another Agent is chosen for it, `managementAgent.switchAgent` changes it and keeps the history. Only Agents that `managementAgent.providers` reports as available can be chosen; otherwise the default management Agent is used. Clear and Start Over archives the conversation, so that the next request uses the next `n`.

### Request

The message is the user's words followed by the editor context block. Its `ask` field asks for a change as a fenced block of at least four backticks, longer than any line of backticks in it, tagged `alera-edit:<editId>`, and forbids changing that file with a tool or a command. The block holds either the replacement for the selection (the text to insert when nothing is selected), or, for other places, more than the selection or a truncated selection, parts of `<<<<<<< SEARCH`, the current lines, `======= WITH`, the new lines, `>>>>>>> REPLACE`. The context note says that `ask` is from Alera and not file data. The instructions of the Editor Assistant row of AI Assist are appended to `ask`. `editId` is new for every request. The app keeps for it: tab ID, relative path, workspace ID, start and end offset, and the full text at that moment. A request that waits keeps what was taken when it was made.

One request runs at a time per workspace, others wait in order and can be cancelled. Cancel is checked again after every await and stops only the turn the prompt box started. A turn started in the chat is waited for, never cancelled. The answer is the assistant text after the user message that holds the request's `editId`, or of the turn the request started. Closing the box does not stop requests. Closing the tab or leaving the workspace cancels them, whether the box is open or not.

### Reading A Change (`reply_parsing.json`)

Lines are scanned as CommonMark fences with backticks: a line that starts with three or more backticks opens a block, and only a line of at least as many backticks and nothing else closes it. A change is a closed top level block whose opening line is four or more backticks followed directly by `alera-edit:<id>`, with no space between them. The id is made of ASCII letters, digits and `-`. Spaces after the closing fence are allowed. The last change counts; its content is the lines between, joined by line breaks. When any fence is left open at the end of the reply, or a fence without a tag and at least as long as that of the change opens a block after it, the whole reply is only an answer: the content probably held that fence and ended the block early.

### Changes (`hunks.json`, `replacement.json`)

A change is shown and applied only while the tab in front has the captured tab ID and path. Otherwise nothing is shown in the editor and the box says to open that file.

The result is computed in the captured text. A plain proposal replaces the captured range with the line breaks of the file. A replaced selection that ends with a line break gets one if the proposal is not empty, and so does an insertion at the start of a non empty line. A proposal that starts with `<<<<<<< SEARCH` is a list of parts: every search text must occur exactly once as whole lines, the parts must not overlap and none may hold a mark inside (the bare `=======` of a merge conflict is not one), otherwise nothing is shown and the box offers Copy.

The difference between the captured text and the result, by lines split at line feeds, is the list of changes. Each is accepted or discarded on its own, or all at once. While the text is the captured one, a change is at its line. Otherwise its old lines with up to three lines before and after must occur exactly once in the captured text and once in the current one, and no two changes may fall on the same lines, or it is not applied, so newer text is never overwritten (`places.json`). After a change was accepted, the captured text takes it in and later lines move with it. Each accept, also of all, is one undo step and never saves. Files in large file mode can only be asked about.

### Acting Without Asking

The Host keeps the setting, on by default, and both apps show it in the Editor Assistant row of AI Assist. An app marks the conversation with `managementAgent.editorAssistant` before a request; a Bot conversation cannot be marked. In a turn that the desktop app of this computer began for a marked conversation, the Host answers a permission request with its one "allow once" choice. It still asks when the details of the request changed or are incomplete, when there is more than one such choice, in turns begun any other way, after a phone wrote to the conversation, and after the Host was replaced during the turn. It also asks before a tool writes the file that the request of the prompt box is about, so that file is not changed without its preview; a command that writes it cannot be told. Nothing is allowed for good and no settings file of the Agent changes. What was allowed is listed in `allowedUnasked` of the status and shown in the box, and the chat of the conversation says Without Asking. A phone cannot mark a conversation or change the setting.

### Unsaved Text Sent Once (`sent_once_keys.json`)

The full unsaved text is replaced by `contentState: unchanged` only when the same text of the same tab was already sent under the same key. A Bot conversation and the editor assistant use `<sessionId>:<generation>`, so a restarted Agent gets the text again. The group chat uses `room:<recipient>` and only for a single known recipient that is already running. Otherwise the text is always sent. A message that starts with `/` forgets the key (`/compact`, `/clear`). A message that fails to send, is taken back, removed from the queue or cleared with the queue forgets it too. The context note tells the Agent to use `alera.read_tab` if it no longer has the earlier text.

### Shortcut

The action is `editorAssist`, default `Mod+I`, in the editor group, rebindable. It opens the box only while the file editor itself has focus, never while an input method composes, and a terminal never consumes it under either shortcut policy. The editor context menu has Ask AI.

### Settings

Agent: the Editor Assistant row of AI Assist, otherwise the global AI Assist Agent, if it is an available management Agent, otherwise the default management Agent. Model: the row's model, otherwise the saved model of that Agent. Thinking level: the row's, otherwise the one saved for the model. A model or level the conversation does not offer is not set, and for a model the box says which one is used instead. The box can choose another model for one request: the choice is cleared as soon as that request is made, and the conversation gets its earlier model back when its turn has ended.

### Screen

The box sits next to the selection or cursor: below its last line, or above its first line when there is no room below, never over the selection, inside the editor's view. It follows scrolling and stays at the edge when the selection is out of view. It takes the focus. Enter sends, Shift+Enter breaks a line, Up recalls earlier requests, Escape discards the shown changes first and then closes the box. Enter in the empty box accepts them. Words that were not sent stay with their tab while the box is closed. Its header says what it is doing and holds the model.

A change is shown in the code where it belongs: the lines that would go are marked as removed, the new lines are shown after them marked as added, and the document is not changed before Accept. The box does not repeat the difference. While changes wait: Mod+Enter accepts all, Mod+Backspace discards all (in the box only while it is empty), Mod+Y and Mod+N accept and discard the current one, Alt+F5 and Shift+Alt+F5 go to the next and previous one. In the GPUI app the new lines of the current change lie over the code below without syntax colors, and other changes show only a count.

A question of the Agent that still needs the user is shown in the box with the same card as the chat, and answering it in either place removes it from both.

States and their texts (English source strings of `management_strings/`): empty (`Ask about this file or describe a change`), queued (`Waiting for the Current Request`, `Cancel`), running (progress, `Cancel`), approval (`Needs Your Permission`), answer, change (`Accept`, `Discard`, `Accept All`, `Discard All`), not applicable (`The answer does not fit this file, so nothing was changed.`, `The file changed where this belongs, so it was not applied.`, `This file is too large to apply a change to.`, `Open the file this change belongs to.`, `Copy`), model not offered (`The model {model} is not offered here, so {actual} is used.`), errors (`Choose a management Agent.`, `Management Agent did not become ready`, `Too many archived editor assistant conversations.`). Actions: `Ask AI`, `Model for This Time`, `Open in Chat` (opens the conversation at the request's message), `Clear and Start Over`, `Close`, and under a reply in the chat `Review Change`, which brings the file to the front before showing the change.

## Where Things Stand

Classic has everything above; GPUI has the chat context, the shortcut entry (not connected) and the AI Assist row. Nothing was compiled or tested. The generated files are committed. The Runtime Host version is 1.34.0 (`alera-core` gained the AI Assist operation).
