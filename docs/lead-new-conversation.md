# New Conversation Of The Lead

The lead of the group chat can go on in a new conversation of its Agent, so that its context does not pile up. The chat, its history and its ID stay the same, so reports of workers, reminders and queued messages reach the new conversation. The Host does all of it (`rust/alera-cli/src/terminal_host/server/lead_fresh_chat.rs`).

## Standing Rules

The lead records lasting rules of the user with `alera.set_rule`, `alera.retire_rule` and `alera.list_rules`. The Host keeps each with a topic, one sentence, the message of the user it comes from and its date. A new rule with the same topic replaces the old one. The active rules are written into the lead's instruction file, so a new or compacted conversation reads them again. All active rules together may take 6000 characters, and text that looks like a password or token is refused.

## When It Is Due

It is due after 20 compactions of one conversation, or when the context after a compaction is still 150% of what the conversation began with. Both are settings.

## When It Is Done

A question to the user that is still open does not hold it back, and neither does a report the lead kept open with a reason. Both are told to the new conversation. A new conversation is started only between turns, and only while the lead is idle, no report is unchecked, no message is queued or on its way, no permission is waiting for an answer and the user sent nothing in the last 10 minutes. It then also waits until the context has reached 85% (a setting) of the size at which the program compacts, or until the prompt cache has expired. A cache that is kept warm does not expire. If the program compacts first, Alera lets it and waits for the next time.

The size is the smallest of the last automatic compactions of this conversation. Without one it is the limit the program's settings name. Without either, only the cache counts. With automatic compaction off, it is the window the model reports. A record is dropped when the model or the setting changes. A compaction the user asked for is not used.

## Modes

- **Ask First** (default): a card says why. **Agree** stores the consent, which survives a restart of the Host, and the Host renews once at the next suitable moment. **Renew Now** does it at once.
- **Automatic**: the Host renews by itself, at most once a day.
- **Off**: nothing happens by itself.

When an automatic attempt fails, the next one waits 5 and then 20 minutes. After three failures the Host stops until the user presses a button or changes the mode, and the apps show why.

**Renew Now** waits for nothing except what would get lost: a running turn, an approval, an unchecked report or a message that did not arrive yet.

## What The New Conversation Is Told

The first message carries a summary the Host writes from what it stores: work that is not accepted, open todos, unanswered questions and the last messages of the user, as short excerpts with IDs and links, at most 6000 characters. Open questions and the messages of the user come first, what does not fit is counted with the tool that shows it, and text that looks like a password or token is left out. The whole earlier chat is in a file the summary names. The Agent keeps the earlier conversation under its own ID, which the Host remembers.

## Compaction Of The Agent Programs

Settings are only read. Checked against official documentation on 2027-01-01.

| Agent | Settings | Default | What Alera receives |
|---|---|---|---|
| Claude Code | `autoCompactEnabled`, `autoCompactWindow` in `~/.claude/settings.json`; `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE`, `DISABLE_AUTO_COMPACT`, `DISABLE_COMPACT` | Depends on the model (about 367K observed on this setup) | `compact_boundary` with trigger and size before; usage per turn |
| Codex | `model_auto_compact_token_limit` in `~/.codex/config.toml` | 90% of the window | `contextCompaction` item; `thread/tokenUsage/updated` |
| Antigravity | None documented | Not documented | No compaction event documented |
| Grok | `[session] auto_compact_threshold_percent` in `~/.grok/config.toml` | 85% | Alera receives no compaction event |
| Devin | `agent.compaction_threshold_tokens` | Not documented | `_cognition.ai/compaction`, which Alera does not read |
| Mistral Vibe | `auto_compact_threshold` | Not documented | Alera receives no compaction event |
| Pi | `compaction.*` in `~/.pi/agent/settings.json` | On, 16K below the window | `compaction_start`/`compaction_end`, which Alera does not read |

Only Claude Code and Codex report compactions to Alera, so only for them can it become due. For the others **Renew Now** still works.

## Apps

Desktop (GPUI and Classic), phone and web show the choices in the lead's settings and a card in the group chat from the time it is due, both with the reason and with what it still waits for. They send `setRoomLeadOption` with a `freshChat.` option, and show nothing with a Host that does not report `freshChat`.

The lead's settings show one line with the number of rules in force. It opens a screen of its own (the whole screen on a phone) with one short row for each rule and a search by name and content. A chosen row shows the whole rule, its date, a link to the message it comes from and a button to remove it. Removing asks first, takes effect at once and is not part of what the settings save. To bring a rule back, the user tells the lead again. The card can be folded to one line and starts folded on a phone. A second press of **Renew Now** within two minutes counts as the same one.
