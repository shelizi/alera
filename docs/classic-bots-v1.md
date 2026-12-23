# Bots

A Bot is a persistent assistant with its own name, picture, purpose, Agent and conversations. The section sits above **Projects** in the left sidebar of both desktop apps (Classic and GPUI), and the project tree always stays available below it. This page describes Classic; the GPUI app behaves the same unless noted.

## Conversations

* **New Bot** asks for a name, an optional purpose, a picture and an Agent, or starts from a template. The user's default management Agent is preselected when it is available.
* Every Bot gets its own conversations. The first one is its Home Chat, and **New Chat** adds more. A conversation of another Bot or of Management Agent is never linked or reused. The conversation ID is reserved before the Host request, so an interrupted creation continues with the same conversation.
* Clicking a Bot opens its Home Chat as a tab in the main work area. A chat has at most one tab. Tabs belong to no Project: switching or removing a Project or worktree never closes them, and they are saved in `management-bot-tabs-v1.json` (GPUI: `management-bot-tabs-gpui-v1.json`), apart from Workspace tabs.
* **Workspace** at the start of the tab strip returns to the editor and Terminals. Closing a chat tab closes only the view: the conversation, its Agent and the draft stay. Close Tab, Next Tab and Previous Tab act on Bot chats while one is on screen.
* After a restart the tabs are listed again without covering the Workspace. A chat that was archived or removed is explained and never replaced by another one. Drafts are kept in memory only.
* The Management Agent dock remains for quick questions. Selecting a chat there that is open in a tab switches to the tab, so a conversation never has two composers.
* Archiving or deleting a Bot archives the conversations made for it and closes their tabs. Conversations that an earlier version had linked to a Bot stay untouched.

## Purpose and memory

The purpose is given to the Agent as its instructions. The Host writes it to `AGENTS.md` (and a `CLAUDE.md` that refers to it) in the folder of the Bot, next to a `MEMORY.md` that all chats of the Bot share and that the Agent may update. A changed purpose reaches an open chat by itself: an idle Agent is closed and loads the instructions with the next message, and a running turn finishes first.

Bots saved by an earlier version, where the purpose was only a local note, ask once before the text is shared.

## Starting and stopping

There is nothing to start or stop. See the lifecycle section of `management-agent-acp.md`.

## Dropping paths

Dragging a worktree or a file from the sidebars onto the chat composer inserts its absolute path at the caret as plain text. Paths with spaces are wrapped in backticks. Nothing is sent, and neither the working folder nor the permissions of the Agent change. The GPUI app accepts worktrees.

## Worktree bookmarks

**Choose Worktree** saves an optional destination for a chat, and **Go to Worktree** opens exactly that worktree without creating a Terminal. A removed, archived or replaced worktree is never substituted. The bookmark does not change where the Agent runs.

## Storage

Bot metadata is stored per app in the local terminal Host support directory: Classic in `management-bots-v1.json`, GPUI in its own file. GPUI can import a snapshot of the Classic Bots, without the ownership of their conversations. Conversations live in the Host and are shared. Bots are not available on mobile.
