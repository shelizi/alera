# New Conversations For Long Agent Conversations

An Agent that worked for a long time, or whose cache expired on a long conversation, sends all of it again with its next request. Before the lead gives such an Agent new work, the Host lets it go on in a new conversation. It stays the same Agent: same tab, same worktree, same title, model, effort, permissions and tracking. The Host decides and does all of it, and the lead reads one line in the answer of `alera.message_worker`.

## When

Only a message of the lead, and only when all work of that tab is accepted, stopped, failed or lost. Work that runs, waits for a check, was sent back, waits for the user or was stopped by a quota keeps its conversation, whatever its length or cache. Words of the user always go where the user sent them.

Then one of these has to be true:

| Reason | Default | Read from |
| --- | --- | --- |
| The cache expired and the content is longer than the limit | 100,000 tokens | The transcript of the Agent |
| It was compacted this often | 6 | Hooks of Claude Code only |
| It did this many jobs | 8 | Stored assignments |
| It is this old | 24 hours | Stored assignments |

A limit of `0` is off. What cannot be read counts as unknown, so an Agent without cache information is judged by count, compactions and age only.

The Agent must be idle, with nothing in the background and no unsent words in its input. Otherwise the message waits and says why.

## How

- **Claude Code**: the Host types `/clear` and sends nothing else until the Agent reports a new conversation ID. Without that within 60 seconds the message is not sent, and after three failures it is failed.
- **Every other Agent**, Codex included: the Host ends the process and starts it again in the same tab with the handover and the message as its first words. This needs a tab that was opened with a launch profile. Without one the message is failed and names the next step. The new process starts with the present model and thinking level: from the transcript of Codex and Copilot, else from what the Host last chose or switched to. What cannot be read stays as in the launch settings, and so does a launch that is a command line. The answer to the lead says so.

The handover is written by the Host from what it has stored: the last task, the last report, the Git state, and the path of a file in `agent-handovers/` of the runtime folder with all earlier tasks and reports. Writing a new one removes those older than 30 days. The old conversation is never asked for a summary. It stays among the earlier conversations of the tab.

The waiting message and the step it is at are stored before anything is typed or ended. A Host that was replaced does not type or send twice. A message that was already leaving is shown as unknown and is not sent again.

## Settings

Under **Advanced** in the dispatch settings of the lead: **Renew Automatically** (default), **Only Mark** or **Never Renew**, and the four limits. A card of work shows whether the Agent gets a new conversation next, or did. Unfinished work with an expired, long conversation is only marked. The settings belong to this computer and are not synchronized.
