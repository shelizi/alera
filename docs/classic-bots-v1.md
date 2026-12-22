# Classic Bots

The left sidebar is stacked: **Bots** is a collapsible section above **Projects**, and the existing project and worktree tree always stays available. The Bots header has **+** for creating a local Bot and **…** for refresh and archived profiles. Its list has a bounded independent scroll region so it cannot take over the project tree.

Click a Bot to open its home conversation in the existing Management Agent dock. Home is the first linked conversation; Alera rechecks that exact session on the current Host. If it no longer exists or is archived, the Bot stays selected but does not open a substitute or create a session. Bots without linked conversations show their available actions in the sidebar.

A Bot has a name, a local notes-only purpose and zero or more linked session IDs. Archiving a Bot hides the grouping without stopping, archiving or deleting its Host conversations. Removing a link affects only the grouping. A Host conversation can be linked to at most one Bot.

* **Link Existing Session** lists available, unassigned management conversations from this Host. Stale/unverified links are not used for navigation.
* **New Session** asks for an available provider and creates a stopped Host conversation with MCP disabled. It never starts a process or sends the Bot purpose. A failed response can be retried in the same pane with the same reserved conversation ID. After reopening the pane, refresh to resolve unverified links; no creation is automatically replayed.
* Selecting a linked session opens that exact conversation in the existing Management Agent dock. Pending approvals and drafts remain scoped to the original Host session and generation. The dock's original entry remains.
* **Choose Worktree** saves an optional local destination for that linked session. The chooser shows the project, workspace, and path so identical names remain distinguishable. It does not switch the active Project, create a Terminal or change where the Management Agent runs.
* **Go to Worktree** opens that exact entry in the existing workbench without creating a new Terminal. It never opens a substitute if the saved worktree was removed, archived, or is no longer verifiable. To edit the destination, choose a different worktree or use **Clear Worktree**. An absent destination never falls back to the current Project.

The versioned metadata inside the local terminal Host support directory contains Bot details and stable navigation IDs, not paths, access grants or transcripts. Existing Bot profiles with no saved worktree remain valid. There is no sync to mobile or GPUI, no per-Bot provider/model default and no automatic objective prompt. Management Agent models and execution remain Host-scoped. To run a workspace-scoped Agent, open the exact worktree and use its existing Terminal workflow.
