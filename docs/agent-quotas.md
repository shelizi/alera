# Agent Quotas

Alera displays agent subscription and usage quotas in a status bar at the bottom of the active workbench. Each provider uses its agent icon and exposes all available windows directly in the bar, including Claude 5-hour, weekly, and Fable quotas and the four shared Antigravity Gemini/Claude-GPT model-group windows (5-hour and weekly for each group). Argon is listed within the shared Gemini group, not as a separate quota pool. An incomplete Antigravity capture is treated as a failed refresh, not a new successful snapshot. Hovering a quota opens a structured card with one row per window, an exact remaining percentage, a semantic completion bar, and a reset countdown in a compact format such as `1d 3h 45m`. Clicking the quota opens the same card and pins it, so it stays visible after the pointer leaves and its contents stay reachable; clicking the quota again, clicking another quota, or clicking anywhere outside the card closes it. Only one card is open at a time. Quotas refresh every 15 minutes, can be refreshed manually from the button immediately after the last agent, and retain the last successful values as stale data when a refresh fails.

The left-to-right provider order is configurable in **Settings → Quotas → Providers**. Claude CCS profiles can also be reordered independently; Default remains first when enabled.

## Supported Providers

- Claude Code, including the default account and manually configured CCS profiles.
- Codex, including the default account and independently configured CODEX_HOME directories.
- Kimi Code.
- Grok Build.
- Cursor.
- Antigravity.
- MiniMax Token Plan.
- Z.ai.
- OpenCode Go and OpenCode Zen.
- Mistral Vibe, for accounts whose Mistral plan includes a Vibe allowance.

Mistral Vibe usage comes from the installed `vibe-acp`, which is started briefly in an empty folder with MCP servers and connectors off, and asked for its own account status. Alera never reads Vibe's credentials. An API key billed per use, a self-hosted server and a signed-out CLI have no allowance to show and are reported as unavailable. New installations enable the provider by default; an existing provider list is left as it is, so turn it on in **Settings > Quotas > Providers**.

## Historical Usage

The desktop **Usage** panel reads Claude Code, Codex, and Grok Build session history from the active host. It shows processed tokens, costs, cache savings, daily activity, and profile, provider, and model breakdowns. These historical costs are separate from subscription quotas and billing.

Grok Build history comes from `$GROK_HOME/sessions/**/updates.jsonl`, falling back to `~/.grok/sessions`. Only persisted `turn_completed` updates with usage are counted; interactive turns without such a record do not appear. Alera reads no Grok credentials and makes no Grok API calls for this history. Scanning runs off the runtime's async executor, streams files line by line, and caches parsed records by file size and modification time. Other Grok logs are excluded.

Grok's per-model usage takes precedence over aggregate tokens so totals are not counted twice. Cache tokens are separated from input, reasoning remains a subset of output, and repeated session/prompt/model records are deduplicated. Provider-reported costs use `10^10` ticks per USD. When only the turn total is available, the cost remaining after explicit model costs is distributed by token share among models without costs; that per-model allocation is an estimate. Without reported cost, Alera uses available model rates or marks the records unpriced.

The Grok transcript format and cost interpretation were verified against [T3 Code's usage parser](https://github.com/pingdotgg/t3code/blob/1f8ed54add4133ac39effceded8fc1fff12d8e03/apps/server/src/usage/usageTranscripts.ts) and [source discovery](https://github.com/pingdotgg/t3code/blob/1f8ed54add4133ac39effceded8fc1fff12d8e03/apps/server/src/usage/UsageService.ts). T3 Code is a reference only, not a runtime dependency.

Grok-aware clients send `includeGrok: true` on both local and SSH usage requests. Requests that omit it retain the Claude/Codex-only response, so older clients sharing an updated runtime do not misclassify Grok. This is additive and does not change the terminal-host protocol version. Persisted desktop Usage snapshots use a new cache version that older apps reject; previous caches are refreshed from the host.

## Quota Hosts

The quota host follows the active workspace. Local desktop and mobile requests go through the runtime-host quota service, which keeps a 15-minute in-memory cache and returns the last successful snapshot as stale data when a provider refresh fails. Automatic reads reuse that cache; the explicit refresh button bypasses it. Each provider lookup has its own 20-second limit, so a slow provider shows its last reading as stale, with the time it was read, while the others update. The reply is sent once every lookup has finished or reached its limit; an Antigravity account on an SSH Host has a deadline of its own. Identical requests that arrive while a lookup runs share that lookup. For the local desktop host, Alera resolves configured variables missing from the GUI process through the user's login shell and sends their values directly to the runtime host in memory. Values are never persisted or returned in quota responses. Alera must be restarted after changing those shell exports because the resolver caches them for the app lifetime. SSH workspaces run `alera runtime-proxy` through the Alera runtime installed on that remote host, so credentials stay on the machine where the agent runs.

A lookup that fails is tried again by the Host after 2, 4, 8, 16 and 32 minutes and then every hour, until it gives a reading; the apps keep showing the last one with its time and the reason. Rows that cannot be read without the user, such as a missing sign-in, are not retried. A manual refresh always asks again. Antigravity is only started for the same login after that wait, because starting it with a revoked login can open a sign-in window.

Mobile exposes a dedicated **Quotas** screen with the same provider ordering, Claude Default and CCS profile configuration, environment variable names, manual refresh, and remaining/reset details as desktop. When a Claude profile is not `ok` and the runtime advertises `agentQuotaClaudeTuiV1`, the card also offers **Try With TUI**. Codex reset credits and their next expiry appear when the runtime advertises `codexResetCreditsV1`. It refreshes when opened and every five minutes while visible. Disabling every provider is supported and produces an empty snapshot rather than falling back to defaults.

Mobile Home shows quotas from all available hosts by default. Use **Settings > Quota Hosts** or **Choose Hosts** beside the Home quota heading to hide hosts that share the same accounts. Each switch applies to all quotas from that host in the Home summary, and hidden hosts are not polled for quotas by that summary. The selection is saved only on this phone by runtime ID, survives host renaming and reconnection, and includes newly added hosts by default. All hosts may be hidden; **Choose Hosts** remains available to restore them. Individual host Quotas screens, provider settings, and desktop behavior are unchanged.

## Codex Reset Credits

For the default Codex account, desktop hover cards, the desktop quota overview, and the mobile Quotas card show how many earned rate-limit resets are available and when the next available credit expires. Alera always asks for confirmation before spending one.

Consumption is account- and offer-scoped. Alera re-reads the active Codex account and current offer immediately before the request, refuses the action if either changed, and requires the account identity from `auth.json`. The opaque offer revision never exposes that identity. Before contacting Codex, Alera stores a pending attempt and its idempotency key in `runtime.sqlite`; a retry after a timeout or restart reuses the same key. If that durable write fails, Alera does not call the provider. The host returns the provider outcome and a refreshed Codex snapshot, then updates all connected quota views.

## Claude CCS Profiles

Configure the Claude provider, Default account, and CCS profiles together in **Settings → Quotas → Claude**. Each profile entry has:

- **Alias**: the familiar command name, such as `ccdev`.
- **Profile**: the CCS instance directory name under `$CCS_DIR/instances` or `~/.ccs/instances`.

Alera sets `CLAUDE_CONFIG_DIR` for each quota query and for new terminals using the selected account. On macOS it reads each profile's scoped Claude Code Keychain item and queries the OAuth usage endpoint directly; older credential files remain a cross-platform fallback. A CCS profile never falls back to Default's legacy Keychain item. Snapshot and force-refresh stay on that OAuth path; if OAuth fails, the profile is reported as unavailable or error without launching Claude. When a profile is not `ok`, desktop hover cards and the mobile Quotas screen offer **Try With TUI**, which scrapes `/usage` for that account only through `agentQuota.fetchClaudeTui` (requires runtime capability `agentQuotaClaudeTuiV1`). Accounts without OAuth or API credentials are reported as signed out without launching Claude.

The default Claude account can be enabled or disabled independently from the Claude provider, so configured CCS profiles remain available without querying Default. When enabled, the status bar shows Default first, followed by every configured CCS profile in settings order using its configured alias. Quota queries do not change the selected account. Use **Active Account** in the quota card to select the account for new terminals.

## Lead Quota Checks And Thresholds

The group chat lead can inspect cached quota readings through `alera.list_agent_quotas` without exposing account emails, tokens, or other secrets. Blocking periods (such as 5-hour, weekly, or monthly limits) mark an account exhausted when any blocking period is depleted, using the latest reset among those depleted periods (and the earliest recovery across accounts). Model-specific limits do not mark the whole agent exhausted. When readings of the same period are at least a minute apart, Alera reports an estimated remaining usable duration (`paceIsEstimate`) based on depletion rate, in which recent readings count more, and reset time; insufficient history, resets, or usage drops report insufficient data.

Remaining-quota threshold reminders fire at `75%`, `50%`, `25%`, and `10%`, and the lead can automatically fail over along **Lead Agent Order** when exhaustion is confirmed. See [Lead Agent Order](management-agent-bots.md#lead-agent-order) for failover behavior.

The lead is also told when an Agent has quota again (`bot_quota_recovered.rs`), with the period, what is left and the next reset. The time alone is not enough: a new reading made after the reset has to show more quota. A limit that was used up and has at least 25 percentage points more in a later reading is reported before that time too, for example after a Codex reset credit was used. A smaller rise is only a window that moves along. The Host makes that reading itself about a minute after the reset, also when no quota view is open. Readings are at least five minutes apart, and a failed one is tried again after the usual 15 minutes. A period with more than `75%` left before its reset is not mentioned, and neither is one whose Agent still cannot work because another whole-Agent limit is used up. In that case the reset of the other limit is reported. Where only limits of model groups are known, one that is used up holds the reminder back too.

Each reset is told once, also after the Host was restarted. One that passed while the Host was off is told after the first reading. Quota reminders that wait at the same time go out together, and they join news about workers that is about to reach the lead. A reminder that was not sent yet is dropped when the quota is used up again.

For an Agent whose quota cannot be read, Alera only knows the reset time the Agent showed when it stopped at its quota. The lead is then told that this time has passed and that the quota is not confirmed. Rate limits shorter than 30 minutes are left out. An Agent without such a time is never mentioned, and account emails are never included.

### Using Up A Weekly Quota

A weekly quota that is left at its reset is lost, so the lead plans its use. `alera.list_agent_quotas` adds a `plan` to every row with a weekly limit of the whole Agent. Limits of single models, monthly limits and paid extra usage are never planned with, and Alera never suggests paying. All figures are estimates, each names its samples, and one without enough data is left out instead of guessed.

- `aheadPercent` compares the use so far with an even pace through the week. A negative value is behind.
- `leftAtResetPercent` is what will be left at the recent pace, or, with less than six hours of readings, at the average of this week (`leftAtResetBasis`). In the first six hours of a week there is no figure without readings.
- `weekPerPeriodPercent` is what a full five-hour period costs of the week (`quota_exchange.rs`). It compares how both figures changed between the same readings. Stretches across a reset are left out. It needs at least three five-hour periods that were each used by 10 points or more and by 60 points together, because providers round the week to whole percent.
- `fiveHourPeriodsLeft`, `usePerPeriodPercent` and `cannotUsePercent` spread what is left over the periods until the reset. Nights are included. `cannotUsePercent` is lost even when every period is used in full.
- `usualWork` shows up to three kinds of work, by model and thinking level, with their mean share of the week and of a five-hour period, and how many more fit until the reset and in the running period. A kind needs three measured pieces of work.

Recent data counts more: a reading for the pace loses half its weight in a seventh of the period, which is a day for a week, and the cost of periods and of work loses half in 14 days. Estimates look at the last 60 days.

The lead is reminded (`bot_quota_use_up.rs`) when at least `10%` would be left, which is about one five-hour period. The first reminder comes one and a half times the needed five-hour periods before the reset, but between 24 and 72 hours, or 48 hours ahead while that need is unknown. The second one comes 12 hours ahead, and none in the last hour. There are at most two until a reset, also after the Host was restarted or the provider corrected the reset by up to 12 hours. One that is no longer true before it was sent is dropped. The reminders use the same switch, queue and message as the ones above. When the running five-hour period is nearly used up, the reminder asks to use another Agent until that period is reset, and so does the threshold reminder of a period that will run out before its reset.

### What The Host Records

- `quotaReadings` holds every reading of every period: the share used or the amount left, the reset time, and when the value was first and last seen. A value that did not change only moves the last time. The Host loads the last 60 days when it starts, so the pace does not begin again.
- `workUsage` holds one row for each turn of dispatched work, from its beginning to its report: the tokens, the model, the thinking level, and its share of the week and of the five-hour period. The turns of one assignment count together as one piece of work.

Neither table is ever cleaned up. They hold no prompts, titles, account emails or tokens of a sign-in. An account whose name cannot be shown is recorded as `#unnamed`.

The tokens come from the transcripts that Claude Code, Codex and Grok keep on this computer, read as for the usage statistics. The change of the quota is taken between the nearest readings before and after the work, at most 45 minutes away, and is split by the tokens that the account used in that time. For this split a cached token counts a tenth and an output token five times. Other Agents, a reset during the work, and conversations that cannot be found have no data. Use of the same account on another computer cannot be seen here, so the share of the work comes out too high then. Subagents of Codex keep transcripts of their own and count as other use of the account.

## Multiple Accounts And Quick Switching

Add Codex accounts in **Settings > Quotas > Codex Accounts** with a name and an absolute `CODEX_HOME` directory on that host. Add Claude accounts under **Claude Accounts** with either a CCS instance name or an absolute `CLAUDE_CONFIG_DIR` directory. Sign in with the corresponding CLI in each directory first; Alera stores only the names and paths. Credential storage and refresh stay with the CLI. The default account remains available.

Click a Codex or Claude quota to pin its card, then choose **Active Account**. The same selector appears in the quota overview. Selection is saved per host on this desktop and applies to newly created terminals. Existing PTYs and running CLI sessions retain their original account: the terminal integration has no safe live account replacement API, so Alera sends no login commands and never restarts sessions to force a switch. Account directories also isolate configuration and conversation history; resuming a conversation requires the history in that account directory.

For example, sign in to separate accounts from PowerShell:

```powershell
$env:CODEX_HOME = 'C:\Users\me\codex-work'
codex login
$env:CLAUDE_CONFIG_DIR = 'C:\Users\me\claude-work'
claude auth login
```

On Linux or macOS, use `CODEX_HOME=/absolute/codex-work codex login` and `CLAUDE_CONFIG_DIR=/absolute/claude-work claude auth login`. Configure those directories on the corresponding quota host. See [Codex authentication](https://developers.openai.com/codex/auth/) and [Claude credential management](https://code.claude.com/docs/en/authentication) for native credential storage behavior.

Quota cards query every configured account independently and preserve default-account pin settings. Named Codex accounts display reset-credit metadata but cannot spend credits through the default-only reset mutation; the default account keeps its existing reset action.

## Environment-Based Plans

## OpenCode Go And Zen

OpenCode is enabled as one provider with separate **Go** and **Zen** snapshots. Alera follows OpenCode's current data location (`XDG_DATA_HOME/opencode`, falling back to `~/.local/share/opencode`) on Windows, macOS, and Linux, then checks the platform-native legacy data location for older installs. It reads the OpenCode API credentials from the target host's OpenCode `auth.json`. Go uses OpenCode's authenticated `/zen/go/v1/usage` endpoint, so its 5-hour, weekly, and monthly percentages and reset times reflect account usage across OpenCode clients and hosts. The published Go limits are $12 per 5-hour, $30 weekly, and $60 monthly, but Alera does not reconstruct them from local message costs. Zen is shown as local 30-day spend from the OpenCode SQLite history when a Zen API key is configured; authoritative Zen balance data is not currently exposed by the provider. Zen rows are labeled **Estimated** and must not be treated as billing records.

Alera stores only environment variable names in its own settings and never API key values. OpenCode credentials remain in OpenCode's `auth.json`. Configure the values on every local or remote host where the provider is enabled:

- Kimi Code: `KIMI_API_KEY` and optionally `KIMI_CODE_BASE_URL`.
- MiniMax: `MINIMAX_API_KEY` and optionally `MINIMAX_API_HOST`.
- Z.ai: `ZAI_API_KEY` and optionally `ZAI_BASE_URL`.

The Kimi, MiniMax, and Z.ai variable names can be changed per host in settings. MiniMax chooses the global or China token-plan endpoint from the configured host.

## How Long A Quota Lasts

The quota lists of the desktop apps and the web client, and the quota page of the phone, show one line below the quota of each Agent (the summary on the phone's Home does not): when it is used up at the present pace, how much is left at the reset, or that there is not enough data yet. Opening it shows how far ahead of an even pace the week is, the five-hour periods until the reset, how much of each to use, what usual work costs, how much more fits now, and a chart of what was left over the week. Every figure is marked as an estimate.

The Host counts all of it from the readings it already has; an app never counts and nothing asks a provider for this. Each row of a quota reply may carry `forecast`, and `agentQuota.history` (`provider`, `accountId`, `periodLabel`) returns at most 120 points of that limit. Both are optional: with an earlier Host the apps show nothing new. The remaining-quota rows of an SSH Host that the desktop reads through `alera runtime-proxy` have no forecast.

The long forecast (`forecast`) is about the week of the whole Agent, else the fullest week of a model group, else a longer limit of the whole Agent. It uses the same rate as `leftAtResetPercent` of `alera.list_agent_quotas` (the recent pace once it covers six hours, before that the average of the week), so it can differ from the shorter-term `pace` of that tool. A limit without a fixed reset, such as a rolling one of Antigravity, is drawn without the line of even use.

Each five-hour and daily limit has a line of its own (`shortForecasts`). It goes by the `pace` of `alera.list_agent_quotas`, which is recent use, but the apps say nothing until the readings cover 15 minutes; a time that has passed is not shown; times are written as a time of day, and its chart is of the present window. A rolling five-hour limit says that it runs out only when the net pace would empty it within five hours, and that there is not enough data until use and replenishment have both been seen. Where an account has several limits, the one that ends first is marked (`soonest`).

## Where The Host Reads Variables From

Quota lookups for the local host run inside the `alera terminal-host` sidecar, which the app starts as a detached child. A GUI launch (Finder, Dock, Spotlight, a `.desktop` entry) starts the app with a minimal environment that contains none of the user's shell rc exports, so the sidecar would not see them either.

The sidecar therefore resolves these variables through the user's login shell (`$SHELL -ilc`), cached for the process lifetime and refreshable through the `shellEnvironment.reload` request. A value already present in the sidecar's own environment always wins, so an explicit override is never masked. This covers `CCS_DIR`, `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `CODEX_HOME`, `GROK_HOME`, `CURSOR_CONFIG_DIR`, `XDG_CONFIG_HOME`, the configurable Kimi / MiniMax / Z.ai names, and the base-URL overrides. The same environment is handed to the **Try With TUI** scrape, so the CLI it launches resolves on `PATH` and reads the same configuration it would in a terminal tab. Windows is unaffected: user and system variables already reach GUI processes there.

Resolved values may be secrets. They are held in memory only, never logged and never written to disk.

## Claude Credential States

A Claude account with no usable OAuth credentials reports which of these it hit, because they need different things from the user:

- **Not signed in to Claude** - no credential store holds anything for that config directory.
- **Claude credentials could not be read** - a credential store holds an entry that could not be read. On macOS this is usually a Keychain item whose access control has not been granted yet; allowing the access prompt resolves it. The probe waits long enough for that prompt to be answered.
- **Claude credentials are not OAuth credentials** - credentials were read but carry no `claudeAiOauth` entry, so the account authenticates some other way.

## Provider Data Sources

- Claude prefers scoped Keychain or credential-file OAuth data and the official usage endpoint. A hidden PTY `/usage` scrape runs only when the user chooses **Try With TUI** for that profile.
- Antigravity scrapes its official interactive usage command in a hidden PTY on normal snapshot and refresh paths.
- Codex first queries the authenticated `wham/usage` backend used by Codex itself, including reset-credit metadata, and falls back to the read-only app-server rate-limit method. Older app-server responses are enriched from the reset-credit endpoint when possible.
- Kimi calls its usage endpoint with the API key from the configured host environment variable, which defaults to `KIMI_API_KEY`.
- Grok reads its existing local login metadata and calls its usage endpoint. A portable Grok is recognized only while its package scripts are exactly one of the known layouts; otherwise the login of `~/.grok` is read. While Grok runs from the package or its home, Alera does not renew the login and only reads with the one that is stored.
- Cursor reads the local Cursor CLI session (`~/.config/cursor/auth.json`, or `$CURSOR_CONFIG_DIR/auth.json` / `$XDG_CONFIG_HOME/cursor/auth.json`) and queries the current-period usage endpoint used by `cursor-agent /usage`. Windows map to Included, Auto, and API percentages. This path is not a documented public Cursor API.
- MiniMax and Z.ai call their plan usage endpoints with credentials read from the target host environment.

Reference projects remain implementation references only and are not runtime dependencies.

## How The Estimates Learn

The Host compares its estimates with what came, by replaying the stored readings: at a quarter, half and three quarters of each finished period it estimates again from only what had been read by then. It does this per Agent and per kind of period (five-hour, daily, weekly), in the background, and calls no model and no provider. A period does not count when it has not ended, when nothing was used, when the provider reset it early or gave quota back, when readings are missing for more than a quarter of it, or when its last tenth was not read.

The comparison runs at most once a day, and once a week other settings are tried. Only two things can change, each from a fixed list: how fast a reading loses weight (the length of the period divided by 14, 7, 3 or 1, or the built-in value) and the shortest stretch of readings an estimate needs (five-hour: 15, 30 or 60 minutes; daily: 15, 60 or 180 minutes; weekly: 6, 12 or 24 hours). A change needs 20 finished five-hour periods, 14 days or 4 weeks, is picked on the older 70 percent and has to be better on the newer ones by at least one point of percent and a tenth of the error, without giving noticeably fewer estimates or telling the time of running out worse. Without that the built-in settings are used. The apps and `alera.list_agent_quotas` estimate with the same settings.

Quota details say how far off the last 12 estimates of what is left were on average, and when the settings last changed. The desktop apps can restore the built-in settings (`agentQuota.restoreForecast`, local only); a later run may adjust them again. The runs are kept in `quotaCalibrations`, where rows are only added.
