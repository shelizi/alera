# Tool Loading, Fixed Instructions And Chat History: Evaluation

Status: evaluation and proposal of 2026-12-31 for the state of Alera 1.33 at `88fb76042`. The numbers and proposals below describe that state. The first four steps are implemented since, see [What Was Done](#what-was-done). The questions were whether Alera should list only a name and one sentence per tool and load the rest when needed, like skills do, and what to do with old chat messages now that all of them are kept.

## Conclusions

- **Do not build an own "find tool / use tool" layer.** Six of the seven programs a Bot can run in already load MCP tools on demand, and Devin has the tools for it. A second layer below theirs saves almost nothing and adds a step and a source of errors to each first use.
- **Help the loading that exists instead.** The programs decide from the server instructions and the tool names whether to look for a tool. Those of Alera are 314 characters long and do not say what the tools are for. This is the smallest first step, together with keeping six central tools loaded.
- **Shorten the 13 longest descriptions afterwards.** They hold 13 KB of the 29 KB of descriptions in the whole catalog.
- **Prefer the answer of a tool over a skill file.** An explanation the Host gives at the moment it matters does not depend on the model remembering to read a file. About 4.8 KB of the 16.4 KB of instructions of the lead can move that way.
- **The memory file is the largest fixed text of the lead, not the tools.** It has about 43 KB, against 16.4 KB of instructions and, when loaded on demand, about 3 KB of tool names.
- **Leave old chat messages where they are.** They take 4 MB of a 45 MB database. The archive costs nothing in the context, because it is never put there. Limit what one search returns instead.

## How The Numbers Were Made

- **Sizes** were computed from the sources, by evaluating the `json!` definitions of `management_mcp.rs`, `management_work_mcp.rs`, `management_room_mcp.rs`, `management_handoff_mcp.rs`, `management_lead_tools_mcp.rs` and `mcp.rs` with the same rules as `catalog()` and `catalog_for()`, and writing them as compact JSON. All 82 names matched `management_tool_access.rs`. Bytes should be exact apart from mistakes in that evaluation, because no Host was compiled or asked.
- **Tokens are an estimate** made with the public `o200k_base` tokenizer. Claude has another tokenizer that counts more, so for Claude the true number is higher, by up to about a third. What a program adds around each tool is not included.
- **Chat numbers** come from this morning's backup copy of the runtime database, opened read only. Only counts, lengths and times were read out. Search times for larger archives come from generated random text on the same computer.
- **No Agent was run and no account was used.** How a program loads tools comes from its documentation or its local help, not from a recorded request. What each one really sends should be confirmed as part of the first step.

## Size Of The Tool List

| Conversation | Tools | Bytes | Tokens (estimate) | Descriptions | Schemas | Names only |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Without a Bot | 39 | 30,742 | 6,800 | 12,727 | 13,638 | 1,289 bytes, 310 tokens |
| Bot, own chat | 67 | 49,920 | 11,100 | 21,782 | 20,239 | 2,219 bytes, 520 tokens |
| Bot, group chat | 71 | 54,750 | 12,200 | 24,377 | 21,986 | 2,335 bytes, 550 tokens |
| Lead, own chat | 76 | 56,793 | 12,700 | 24,645 | 23,091 | 2,544 bytes, 590 tokens |
| Lead, group chat | 81 | 62,696 | 14,100 | 27,677 | 25,343 | 2,698 bytes, 630 tokens |

The rest of the bytes are names, annotations and JSON punctuation. A name and the first sentence of each description for the lead in the group chat would take 12,107 bytes or about 2,500 tokens.

- **Antigravity and Devin get a larger answer.** `client_catalog` repeats the schema of each tool as `parameters` for them, so the list of the lead has 89,173 bytes. Whether that copy reaches the model could not be found out.
- **Agents in ordinary terminals** use the other server in `mcp.rs`: 24 tools, 12,695 bytes, about 2,800 tokens.

### Largest Tools

| Tool | Bytes | Of it description | Who has it |
| --- | ---: | ---: | --- |
| `ask_user` | 2,329 | 1,108 | Group chat |
| `list_agent_quotas` | 2,087 | 1,885 | Everyone |
| `propose_worker` | 2,058 | 1,470 | Everyone |
| `message_worker` | 1,857 | 1,491 | Bots |
| `search_room_messages` | 1,842 | 826 | Bots |
| `search_tabs` | 1,619 | 767 | Everyone |
| `hand_to_lead` | 1,509 | 1,019 | Everyone but the lead |
| `upsert_todo` | 1,494 | 768 | Bots |
| `propose_agent_message` | 1,469 | 954 | Everyone |
| `send_agent_keys` | 1,460 | 779 | Lead |

For the lead in the group chat the ten largest tools take 28% of the bytes and the twenty largest 45%. Groups are smaller than they feel: the six tools for merge batches have 3,928 bytes (880 tokens), the six for todos and schedules 3,890 (890), those for moving around in the desktop window 6,124 (1,360).

### What That Costs

- **In the context:** 14,100 tokens are 1.4% of a window of one million and 7% of one of 200,000.
- **In money or quota:** the list belongs to the start of the prompt, which is read from the cache after the first request. For Claude Opus 5.6 a cached token costs a twentieth of a new one, so the whole list costs about 0.003 USD per request at API prices. The expensive moment is a cold cache.
- **In accuracy:** Anthropic writes that choosing the right tool gets worse beyond 30 to 50 available tools ([tool search](https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool)). Every Bot is above that. This is a better reason for loading on demand than the bytes.

## How Agents Load MCP Tools Now

| Agent | Local version | On demand? | What the model has at the start | Source |
| --- | --- | --- | --- | --- |
| Claude Code | 2.1.358 | Yes, by default | Tool names and server instructions. `ToolSearch` loads the rest. A tool with `_meta["anthropic/alwaysLoad"]` is loaded at once. Descriptions of tools loaded at once and server instructions are cut after 4,096 characters | [MCP](https://code.claude.com/docs/en/mcp), and seen in the chat of the lead |
| Codex | 0.178.0 | Yes, by default since 0.142.2 when model and provider support it | For a deferred MCP server its name and description only. The tool list is also cached between starts | [Release 0.142.2](https://github.com/openai/codex/releases/tag/rust-v0.142.2), [tool search](https://developers.openai.com/api/docs/guides/tools-tool-search), [configuration](https://learn.chatgpt.com/docs/config-file/config-reference), `codex features list` |
| Grok | 1.0.122 | Yes, through `search_tool` and `use_tool` | The two search tools. Whether small servers are also listed directly is not documented | [User guide](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/07-mcp-servers.md) |
| Antigravity | 1.6.4 | Yes, by default | Tool names and the folder with one schema file per tool. The Agent reads the file, then uses `call_mcp_tool`. `eager` in its settings loads a tool at once. When the files cannot be written, all are loaded at once | [MCP](https://antigravity.google/docs/mcp), `agy changelog` (also names a budget of 20,000 tokens for customizations) |
| Pi | Not installed | Yes, by default | MCP tools are reached from scripts (`codemode`) and not declared. `deferred` uses `tool_search`, `direct` declares them | [MCP](https://docs.earendil.com/pi/latest/mcp). What `@openma/pi-acp`, which Alera uses, chooses: not found |
| Mistral Vibe | Not installed | Yes: "the agent finds a server's tools through tool search" | Not found. Tools of the last start are kept | [MCP servers](https://docs.mistral.ai/vibe/code/cli/mcp-servers) |
| Devin | 3000.18.13 | Not found | It has `mcp_list_tools`, which includes the schemas, and `mcp_call_tool`, which suggests loading on demand. No page says what the prompt has at the start | [Hooks](https://docs.devin.ai/cli/extensibility/hooks/lifecycle-hooks), [changelog, 2026.3.16](https://docs.devin.ai/cli/changelog/stable) |

These run only in terminals and get the smaller list of 24 tools:

- **GitHub Copilot** 1.0.109 defers above about 30 tools on supported models, with `deferTools` per server ([tool search](https://docs.github.com/en/copilot/concepts/agents/copilot-cli/tool-search)). The 24 tools of Alera alone stay below that.
- **Cursor** keeps names and puts the descriptions into a folder. It reports 46.9% fewer tokens in runs that used an MCP tool, with a large spread ([blog](https://cursor.com/blog/dynamic-context-discovery)). This speaks for loading on demand in the program, not for a second layer.
- **OpenCode 2** offers MCP tools through its Code Mode by default ([MCP servers](https://opencode.ai/v2/docs/mcp-servers/)).

**A warning from practice:** in an open report about Grok, `search_tool` did not find tools of a server with 113 tools ([issue 37](https://github.com/xai-org/grok-build-plugin-cc/issues/37)). The cause named there is a double underscore in tool names, which those of Alera do not have. It shows what a failing search looks like: the Agent believes that the tool does not exist.

### Effect On The Prompt Cache

- **Loading on demand in the program keeps the cache.** Anthropic and OpenAI both append a found tool to the conversation, and the text before it stays the same ([Anthropic](https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-use-with-prompt-caching)).
- **Changing a declared tool throws all of it away**, tools, system text and messages. On newer Claude models it also makes earlier thinking blocks invalid. So the list of a running conversation must not change with its state, which is already the rule in `management_tool_access.rs`.
- **A found tool stays in the conversation** until it is compacted. Afterwards it may have to be found again.

## Comparison

Numbers are for the lead in the group chat.

| Way | Saves | Extra steps | Risk of errors | Prompt cache |
| --- | --- | --- | --- | --- |
| Keep as it is | Nothing more. Programs that defer already save about 13,000 tokens | One search per tool group | The present server instructions do not say when to search | Good |
| Shorter descriptions | At most 300, 400 or 600 bytes each saves 10.5, 7.9 or 4.8 KB (roughly 2,400, 1,800 or 1,100 tokens) where all tools are loaded at once. With loading on demand only the tools that are used get smaller | None | Low when conditions stay and only background goes. A rule that disappears from both places is lost | One new cache after the update |
| Own `find_tool` and `use_tool` | About 13,000 tokens, but only for a program that loads everything. None is known for certain | One or two per new tool, on top of the search of the program | High, see below | Good, because the list is short and fixed |
| Workflow text in skill files | Up to about 4 KB of the instructions | One file read per topic and conversation, again after compaction | Medium: the model has to notice that it needs the file | Good, the file is appended |
| Workflow text in tool answers, refusals and wakes | The same 4 KB | None | Low: the Host decides when it is shown | Good, it is appended |

**Why not an own layer.** `use_tool` would hide the real tool from everything that works with its name today:

- The program asks the user for approval by tool name and by `readOnlyHint`. One tool that can do everything can only be allowed or refused as a whole.
- The schema would be data in an answer, so the program could no longer check the arguments before the call. More calls would fail in the Host.
- `hands_work_on`, the history of a chat and the tool titles in the apps would all have to look inside the arguments.
- In Claude Code the way to one tool would become search, `find_tool`, `use_tool` instead of search and use. In Antigravity it would be longer still.

It would be worth another look only if a program that matters is proven to load everything, and then only for that program.

**Why not skills first.** Codex, Claude Code and the others each have their own folder and rules for skills, so Alera would have to write and update several copies. A plain file in the folder of the Bot works everywhere, but it depends on the model remembering to open it. The user prefers fewer steps and mechanisms over memory, and an answer of the Host meets both.

## Fixed Instructions

`BotInstructions::render` writes 16,426 bytes (about 3,700 tokens) for a lead with the default purpose and 9,281 bytes (2,100 tokens) for another Bot, without the text the user wrote. The older version that is installed has 12,815 bytes for the lead.

### Has To Stay

These decide how the Agent acts before it uses any tool, so there is no moment at which the Host could add them.

| Part | Bytes | Reason |
| --- | ---: | --- |
| Name, purpose, memory, how to work | 2,462 without the purpose | Who it is and that it ends its turn instead of waiting |
| `PASS_ON` | 2,034 | The words of the user are passed on unchanged. A mistake here is not noticed. The second half, on choosing an Agent, repeats descriptions and can be shortened |
| `ASK` | 1,415 | Otherwise questions end up in the last lines of an answer |
| `LEAD_WORK` | 1,036 | What it may not hand on. The Host also refuses it |
| `CHECK` | 998 | A report is not a success |
| `NEXT` | 931 | Needed at the end of each turn |
| `CITE`, `NEWS`, `IN_A_ROW` | 752, 735, 641 | Shape of each answer |
| Lead paragraph | 154 or 301 | Its role and whether it asks first |

### Can Be Shown When Needed

| Part | Bytes | Better place | What stays |
| --- | ---: | --- | --- |
| `LONG_CHECK` | 1,537 | The answer of `check_assignment` when the change is large, and only the paragraph for the program that runs | "Read large changes in a subagent, not in this turn" |
| `TIMERS_AND_TODOS` | 1,143 | Descriptions of the todo tools and the reminder of the Host, which already carry most of it | One line: use todos and schedules, not memory |
| `MERGE_BATCHES` | 597 | The answer of `create_merge_batch`, with the next step in each answer after it | "Merge batches only with `merge_batch_branch`, never with Git", because Alera cannot block Git |
| `WEEKLY_QUOTAS` | 559 | The answer of `list_agent_quotas`, whose description says the same | One line: look at the quotas before handing out large work |
| `HANDED_OVER` | 507 | The message that hands the conversation over | Nothing |
| `OTHER_BOTS` | 463 | The answer of `list_bots` | One line |

Together 4,806 bytes, about 1,070 tokens. With the lines that stay, about 4 KB are saved, a quarter of the instructions.

**Repeated text.** Each wake about a worker ends with 1,020 bytes (230 tokens) that say much of `CHECK`, `ASK` and `NEWS` again. The fixed text is read from the cache, but each wake adds a new copy to the conversation. There were up to 386 wake records on one day, and several can share one message. The text of the wake could shrink to one sentence, while the fixed text stays, because it survives compaction.

### Memory

`MEMORY.md` of the lead has 42,680 bytes. Its content was not read for this evaluation. It is more than two and a half times the instructions, and it only grows. It has to be read once per conversation and again after compaction. A mechanism is better than a request to keep it short:

- **An index of at most 8 KB is always read**, with one line per topic, and topics are files of their own.
- **The Host tells the Bot once when the index is too long**, with its size, as part of a wake. It never shortens the text itself, because the memory belongs to the Bot and the user.
- Splitting the existing file is work for the lead with the agreement of the user, not for a migration.

## Old Chat Messages

### Present State

- **3,735 messages** with 1.18 million characters since 2026-12-26, about 1,000 on a full day. Half have at most 196 characters, 94.5% at most 1,000, the longest has 3,583.
- **They take 4.0 MB** with their share of overhead in a database of 45 MB, about 1.1 KB per message.
- **The database is large for another reason:** `managementToolDetails` takes 26.4 MB, 58%. It has its own limit of 24 MB per conversation. `roomChangeDiffs` takes 4.2 MB and is limited too.
- **One project had reached the limit** of 2,000 messages (`KEEP_PER_PROJECT`) after which old ones were deleted until now.

### What Happens When All Are Kept

| | Now | About 5 weeks (36,500) | A year (365,000) |
| --- | ---: | ---: | ---: |
| Size of the messages | 4 MB | 37 MB | 0.37 to 0.4 GB |
| Exact search that finds nothing, the slowest case | 5 ms | 41 ms | 416 ms |
| Opening the newest page or one message | below 1 ms | below 1 ms | below 1 ms |
| Copying the database for a backup | Not measured | 0.3 s | 1.4 s |

The two columns on the right were measured with generated text in a small table without the other columns and joins, so expect somewhat more. Opening the chat does not get slower, because it reads the newest messages by their number.

### Archive Or Not

| Way | Size | Search and opening | Backup | Complexity |
| --- | --- | --- | --- | --- |
| Leave in place | 0.4 GB a year | As above | Each copy grows with it | None |
| Second table in the same file | The same | The newest are searched faster, a full search is not | The same | High: replies, pins, questions, files, copies and requirements refer to `roomMessages`, many with `ON DELETE CASCADE` |
| Second database file | The same, but the main file stays small | A full search reads both files | Old data has to be copied only once | Highest: no foreign keys between files, two files to keep consistent |
| Compressed in blocks of 200 | Text shrinks to 37%, 0.89 of 2.41 MB | Every search has to unpack everything, and a message cannot be read alone | Smaller | High |
| Compressed one by one | Text shrinks to 69% | The same | Slightly smaller | Medium |

**Recommendation: leave them in place.** An archive would save space that does not matter and would touch every part that refers to a message. In this order, when it becomes necessary:

- **Now, with the change that keeps all messages:** look at queries that read the whole table. The one that finds what news of a worker belongs to (`origin_of`, by `targetKind` and `targetId`) has no index and scans until it finds something. An index costs little and matters more than an archive, because this runs inside a write.
- **When an exact search regularly takes more than 300 ms,** at about 250,000 messages or eight months at the present rate: add a full-text index with three-character pieces. In the test it answered in 0.06 ms, but it took 1.8 times the space of the messages and 9 seconds to build for 36,500. It cannot find words of one or two characters, which are common in Chinese, so those keep the present search.
- **An archive only when** the messages pass about 1 GB (more than two years), or copying the database delays an update noticeably, or phones and small servers with little space become usual Hosts. Then a second file by year, read only when the user looks for something older.

**Backups grow faster than the chat.** The script for changing the Host on this computer keeps a full copy each time. They already take 1.5 GB. Keeping only the last few would save far more than an archive. This concerns development, not the product, and nothing was deleted.

### How Much History Reaches The Model

The stored chat is not part of the context. These are the ways in:

| Way | Limit today | Size |
| --- | --- | --- |
| Outline with a message | 30 lines of at most 100 characters each, plus who, where and link | A few thousand characters |
| Wake about work | 16 KB for the whole message | At most 16 KB |
| `read_room_message` | None when reading, but a message is cut to 16 KB when it is stored | Longest at present 3,583 characters |
| `read_handed_over_chat` | About 24 KB of text for each answer | About 24 KB |
| `search_room_messages` | 20 messages by default, at most 50, each 1,000 characters | See below |

So `read_room_message` needs no further limit. The search is the only way without a limit for the whole answer. Each result also carries about 426 bytes (160 tokens) of IDs, names and times.

| Search answer | Text, middle | Text, highest | Tokens at the highest, with IDs |
| --- | ---: | ---: | ---: |
| 50 results, 1,000 characters (today, on request) | 13,036 | 26,626 | 24,000 |
| 50 results, 300 characters | 8,169 | 13,866 | 16,000 |
| 20 results, 1,000 characters (today, by default) | 5,227 | 12,712 | 11,000 |
| 20 results, 300 characters | 3,293 | 5,798 | 7,000 |

Middle and highest are over neighbouring messages of the real chat. A search for a word common in long reports can come closer to the theoretical 50,000 characters, about 38,000 tokens. The real text has about 0.6 tokens per character.

**Recommendation: shorter excerpts that depend on the number of results, and one limit for the whole answer.**

- **Up to five results:** 1,000 characters each as today, so that usually no second step is needed.
- **More than five:** 300 characters around the words that were found. 62% of all messages are complete even then, and `truncated` with the link already leads to `read_room_message`.
- **At most 16 KB for the whole answer,** the same as a wake. When it is full, the answer ends early and `nextCursor` continues, so nothing is lost silently.
- **Leave out `messageId`,** because `link` contains it, and empty fields.

The Host does all of this by itself. The model neither has to choose a length nor to remember a rule, and a normal question needs no more steps than today.

## Order Of Work

| Step | Content | Size | Why in this place |
| --- | --- | --- | --- |
| First | Rewrite the server instructions to at most 512 characters: work for Agents, questions to the user, chat history, merge batches, todos and schedules, desktop. Mark `ask_user`, `message_worker`, `propose_worker`, `list_assignments`, `get_assignment` and `accept_assignment` with `anthropic/alwaysLoad` for Bots | One small change in two places | Fewer searches for the most used tools at a cost of about 1,840 tokens. Codex advises that the first 512 characters stand alone |
| Second | Limit the answer of `search_room_messages` as described, and add the missing index | Small | The only answer without a total limit |
| Third | Shorten the 13 descriptions above 600 bytes, most important condition first | Text only | Helps every program, also when it searches |
| Fourth | Move the six parts of the instructions into answers, one at a time, and shorten the end of a wake | Medium | Each needs a test that the rule still arrives |
| Fifth | Memory with an index | Medium, needs a decision of the user | Largest saving in the chat of the lead |
| Not planned | Own tool search, skill files for workflows, chat archive | | Reasons above |

The `_meta` mark is documented for Claude Code. For Antigravity only a user report in its forum names a mark of the server (`antigravity/alwaysLoad`), so nothing should rely on it. Other programs are expected to ignore the field, which has to be tried. Each change of the catalog is given to a running Bot between two turns by `newer_tools.rs` and costs one new cache.

## What Was Done

- **First and second step:** in Alera 1.33. The server instructions say what the tools are for (`management_mcp_guide.rs`), and the search of the chat has shorter excerpts and one limit for the whole answer (`room_search_excerpts.rs`).
- **Third step:** in Alera 1.34. The 13 longest descriptions lost background and repetition. Limits, conditions and rules such as "no automatic retries" stay, and a test in `management_tool_access.rs` holds them.
- **Fourth step:** in Alera 1.34. The six parts come with an answer or a message (`management_lead_rules.rs`), and one line stays for each. An update about a worker ends with one sentence of 244 bytes instead of up to 1,170. What only that end said is now in `CHECK` and `NEWS`. See "Rules that come when they are needed" in `management-agent-group-chat.md`.

Bytes of the tool list, computed as above. The numbers before are those of 1.33 with the first two steps and one more tool, so they differ from the table further up:

| Conversation | Tools | Before | After | Saved |
| --- | ---: | ---: | ---: | ---: |
| Without a Bot | 40 | 31,986 | 29,936 | 2,050 |
| Bot, own chat | 68 | 51,300 | 48,283 | 3,017 |
| Bot, group chat | 72 | 56,130 | 52,781 | 3,349 |
| Lead, own chat | 77 | 58,173 | 54,979 | 3,194 |
| Lead, group chat | 82 | 64,076 | 60,550 | 3,526 |

Bytes of the instructions, without the text the user wrote:

| Instructions | Before | After |
| --- | ---: | ---: |
| Lead | 16,426 | 13,229 |
| Other Bots | 9,281 | 9,490 |

The six parts went from 4,806 to 1,400 bytes. `CHECK` and `NEWS` grew by 209 bytes for every Bot. No Agent was run with the shorter text, so the comparison below is still open.

## How To See Whether It Works

Compare one week before with one week after, on the same kind of conversation and program. All of it can stay on this computer.

- **Size at the start:** the `used` value of the first `usage_update` in a new conversation. Claude Code and Codex already report it. For the tools alone, compare with a conversation without a Bot.
- **Extra steps:** calls of `ToolSearch`, `search_tool` or `mcp_list_tools` and reads of tool files for each turn, and how often the same tool is searched again. The first step should lower it. When it rises, the wrong tools are loaded at once.
- **Errors:** answers "Unknown management tool", "Unknown management argument" and "Only ... can use this tool" for 100 calls. This must not rise after descriptions were shortened.
- **Missed rules:** questions to the user written as text without `ask_user`, direct `git merge` beside a batch, reports without a decision. Any rise after text was moved means that text has to come back.
- **Cache:** the share of `cache_read_input_tokens` in the first request after a pause, which Claude Code reports.
- **Chat search:** size of each answer, and how often `read_room_message` follows. When it follows after more than about a third of all searches, 300 characters are too short.

A step stays only when the start gets smaller or searches become fewer, and errors and missed rules do not rise.

## Open Points

- What Devin and `@openma/pi-acp` put into the first request, and whether the repeated `parameters` reach the model of Antigravity or Devin.
- How Grok treats a server of this size. Its documentation gives no limit.
- True token numbers for Claude. They need a request to Anthropic, which was not made.
