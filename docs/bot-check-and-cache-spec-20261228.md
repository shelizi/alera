# Automatic Check And Prompt Cache Spec

Status: agreed with the user on 2026-12-28. The Host part is implemented (`keep_warm.rs`, `keep_warm_plan.rs`, `keep_warm_asking.rs`, `agent_cache_reading.rs`). This replaces the fixed daily limit of 30 wakes and joins the check for silent work with keeping the prompt cache of an Agent alive.

## Goal

A long conversation costs much less while the provider still has it in its prompt cache. When a conversation is about to lose its cache although its work goes on, the Host asks once how things stand. That finds stuck work and keeps the cache with the same request.

## What Is Known About A Cache

The Host works out one `cache` object for each conversation. It reads only usage records that the Agent writes on this computer, or the usage that a native connection reports itself. It never reads credentials and never calls a provider.

| Agent | Time of life | Source | Basis |
| --- | --- | --- | --- |
| Claude Code | 1 hour or 5 minutes | `usage.cache_creation` (`ephemeral_1h_input_tokens`, `ephemeral_5m_input_tokens`) of the last request that wrote to the cache; it ends that long after the last request | `estimated` |
| Codex | 30 minutes | `cached_input_tokens` in `token_count`; the time is from the documentation of OpenAI | `estimated` |
| Copilot | as recorded | `cacheExpiresAt` and `cacheTtlSeconds` | `reported`, otherwise unknown |
| Grok, Devin, Antigravity and all others | unknown | nothing is read; the last request is the last status of the Agent | none |

- Requests of subagents never count for the main conversation.
- Files are read from their end and only when they grew, off the server actor. A missing, changed or unreadable file means unknown, never an error.
- An unknown time is never shown as a countdown, and is kept alive only when the user switches it on for that Agent and says how often.

`cache` is `{expiresAt?, ttlSeconds?, basis?, nextCheckAt?, contextTokens?, cachedTokens?, keeping, stopped?}`. `keeping` is true while the Host will ask before the end. `stopped` is `missed`, `idleUser`, `noOpenWork`, `off` or absent.

## Settings For Each Agent

The user decides for each kind of Agent whether its conversations are kept alive and after how many minutes without a request.

| Agent | At first | Minutes |
| --- | --- | --- |
| Claude Code | on | 50 |
| Codex | on | 25 |
| Copilot | on | 25 |
| Grok, Devin, Antigravity and all others | off | empty until the user enters them |

- Where the end is known, the Host never asks later than two minutes before it, whatever was entered. A recorded time of life below 10 minutes, such as 5 minutes of Claude, is never kept alive, also when the switch is on, because every request would come too often.
- Where the end is unknown and the user entered the minutes, `basis` is `configured` and `expiresAt` is the last request plus these minutes. The apps say that this follows the setting of the user and was not found out. The Host asks at that moment, or up to two minutes later.

## When The Host Asks

- After the minutes of its Agent without a request. Every request of the conversation, whoever caused it, starts the time again.
- Never while the Agent works, shows an approval or a choice, has text in its input, or has a message on its way. It is asked as soon as that is over, if the cache is still alive. After the end nothing is sent, for example when the computer slept.
- **Lead**: only while it has open work. It is told to look at its Agents with its tools. It answers with an agreed word when nothing changed, and the Host then posts nothing. Otherwise its answer is posted like any other, so stuck work and work that waits for the user is noticed.
- **Other Agents**: only for work that is not closed, such as one that reported and waits for a decision or for a check to end. The Agent is told to change nothing and to answer with the agreed word. This turn is no report: it does not change the assignment, does not wake a Bot, does not appear in the chat, is not a finished turn in the Agents page and sends no notification.
- A program that does not run is not started for a check. Work that is still running or waits for an answer counts as open, but its Agent is asked only once it reported and is idle.
- Accepted, stopped, failed and lost work is left to expire.
- The present check after 20 minutes of silence (`silentMinutes`) stays as it is, for Bots only. Keeping a cache alive neither replaces nor delays it: both run. When it wakes the lead, that request starts the time of the lead's cache again.

## When It Stops

- All work is closed, or the user wrote to no Bot or Agent for 5 hours. The next message of the user starts it again.
- The answer to a keep-alive request did not come from the cache: fewer than half of the input tokens were cached. It stops for this conversation until its next real request. Where an Agent records no cached tokens, this cannot be told and does not stop it.
- It is switched off, or three requests in a row failed. The pause after three failures is the existing one.
- Nothing is sent for a conversation that is archived or closed.
- A miss, failures and what the user typed into a Terminal are kept in memory only, so a new Host does not know them. Messages in the group chat are known.

## Limits

- Wakes of a Bot have a limit of 200 a day, which can be changed (`wakesADay`). A request that only keeps the cache alive or checks on time is counted on its own and never uses up that limit. It works while the wakes are used up.
- `checksToday` counts these requests per conversation and local day.

## Contract

All fields are additive, and no protocol version changes. The feature name is `keepWarm`.

- `room.lead.cache`, `cache` on every worker of `rooms` and `roomBoard`, and `cache` in the status of a management session.
- `room.keepWarm`: `{enabled, idleHours, silentMinutes, checksToday, agents}`, and `agents` is a list of `{agentType, name, enabled, minutes, defaultEnabled, defaultMinutes, known}` with every Agent the Host can start. `minutes` is 2 to 240, or null where nobody entered any; then it cannot be switched on. `idleHours` is 1 to 24, 5 by default. `silentMinutes` is 5 to 120, 20 by default. It is on by default.
- `setRoomKeepWarm` with any of `enabled`, `idleHours`, `silentMinutes` and `agents` (a map from `agentType` to `{enabled?, minutes?}`; `minutes: null` restores the default), under the rule of `setRoomLiveReplies`.

## In The Apps

The same in Classic, GPUI and on the phone.

- Beside the lead in the composer, and beside each Agent on the board and in the strip of working Agents: the remaining time and the size of the conversation, for example `~42 min · 186K`. `~` and the tooltip "Estimated" mark an estimated end. A time from the setting of the user is marked with a sign of its own and the tooltip "By Your Setting". An unknown end shows only the size.
- The time is shown in minutes and is drawn again once a minute, in the last five minutes every ten seconds. Under 10 minutes it has the color of waiting; afterwards it says "Expired" in muted text. A small sign says that it is being kept alive, and the tooltip why it stopped.
- `Automatic Checks`, which opens from the time beside the lead and from the lead settings, has the daily limit of automatic turns, the switch, one row for each kind of Agent with its own switch and minutes, the other times and how often the Host asked today.

## Tests

Time is injected. No test starts a real Agent or reads the files of the user.

- Reading each format, a subagent, a growing file, a cut line, a missing file.
- Defaults and changed settings of each Agent, minutes beyond a known end, an unknown Agent that the user switched on.
- Due times for 1 hour, 30 minutes, 5 minutes and unknown; reset by any request; sleep past the end.
- Not while working, waiting, typing or with a message on its way.
- The agreed word is posted nowhere and changes no state; any other answer of the lead is posted.
- Stop and start by closed work, by the user, by a miss, by three failures and by the switch.
- The count of its own and wakes that are used up.
