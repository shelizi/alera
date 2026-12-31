# Phone Strings

The sentences of the phone app's own screens. Each entry is the English sentence with its Traditional Chinese, Simplified Chinese and Japanese text, in that order. Sentences of the chat, the group chat and the Bots are in `packages/alera_management_ui/l10n/`.

| File in `mobile_strings/` | Sentences of |
| --- | --- |
| `accounts.json` | Accounts, cloud devices and configuration synchronization |
| `agents.json` | Agent dashboard, feed, history and context |
| `automations.json` | Automations |
| `dictation.json` | AI dictation |
| `files.json` | Files, folders, the editor, search and transfers |
| `git.json` | Changes, diffs, commits and AI review |
| `git_branches.json` | Branches, synchronization, integration, stashes and tags |
| `git_history.json` | History, blame and comparisons |
| `hosts.json` | Hosts and pairing |
| `notices.json` | Background and push notifications |
| `projects.json` | Projects |
| `quotas.json` | Agent quotas |
| `reviews.json` | Pull requests and hosted reviews |
| `settings.json` | App and Host settings, updates and diagnostics |
| `terminals.json` | Terminals and tabs |
| `workspaces.json` | Workspaces, sections and tags |
| `general.json` | Sentences of several topics, and what none of the others covers |

## Adding A Sentence

1. Put it in the file of its topic, at its place in the order of the English keys. A sentence is in one file only.
2. Run `dart run tool/generate_mobile_localizations.dart` in `mobile`. It refuses a sentence that appears twice, a file that is not sorted, and a translation with other placeholders.
3. Commit the JSON together with `lib/src/app/localization/mobile_strings.dart`. When that file conflicts, do not merge it by hand: resolve the JSON and generate again.
