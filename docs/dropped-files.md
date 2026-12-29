# Files dropped from the computer

Files dragged from File Explorer or Finder onto the tabs or the editor of a pane open as tabs in that pane, in Classic and in GPUI. The terminal still inserts the path, the chat still attaches the file, and the Explorer still copies files into the project.

## What opens

- A file of the project opens as its normal tab. Links are followed first, so a link in the project that leads out of it counts as a file outside.
- A file outside the project opens for editing and saves to its original location. Its tab has a mark, and the tooltip shows the full path.
- Up to 20 files open per drop, in order, with the last one in front. A file that is already open is shown instead of being opened twice.
- Folders, missing files and files over the limit are named in one message. A folder dropped on the Explorer is still copied into the project.
- Images and PDF files open in the viewers of Classic. GPUI has no image viewer, so it uses the Windows document preview where one is installed and otherwise offers the default application. When several files are dropped, GPUI names the ones it cannot show instead of asking for each.
- A binary or a file over the size limit of the editor (10 MB in Classic, 256 KiB in GPUI) is not loaded as text. The default application is offered instead.
- Markdown from outside opens as text, because its preview reads images and links from the project.

## After a restart

The tabs come back. Classic keeps them in the tab records of the Host, with the file in `externalFilePath` and the mark `privateFile`. GPUI keeps them in its saved layout under a key that starts with `@alera-outside:`. An older GPUI leaves such a key out.

## Who can read them

Only the user can open a file outside the project, by dropping it on the desktop. No request of the Host, the phone, the web client or an Agent can do it, and none of them can read such a tab: the phone has no path it may read, and `mcpEditorSource`, `McpPreviewRegistry` and `mcp_native_editor_target` refuse it. The name of the tab and the stored path are still part of the tab list. Each document is read from its own folder, so nothing beside it in the tree becomes reachable.
