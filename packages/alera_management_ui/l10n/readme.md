# Chat Strings

The sentences of the chat, the group chat and the Bots, shared by Classic, mobile, web and GPUI. Each entry is the English sentence with its Traditional Chinese, Simplified Chinese and Japanese text, in that order.

| File in `management_strings/` | Sentences of |
| --- | --- |
| `bots.json` | Bots, the lead, schedules, the order of dispatch |
| `chat.json` | A conversation with an Agent: composer, transcript, tools, models, files |
| `computers.json` | Other computers, pairing, access and synchronization |
| `rooms.json` | The group chat |
| `terminals.json` | Terminals |
| `work.json` | Work, reviews, checks and merges |
| `general.json` | What none of the others covers |

## Adding A Sentence

1. Put it in the file of its topic, at its place in the order of the English keys. A sentence is in one file only.
2. Run `dart run tool/generate_management_localizations.dart` in `packages/alera_management_ui`. It refuses a sentence that appears twice, a file that is not sorted, and a translation with other placeholders.
3. Commit the JSON together with `lib/src/management_strings.dart`. When that file conflicts, do not merge it by hand: resolve the JSON and generate again.

A new topic file also needs its line in `MANAGEMENT_CATALOGS` of `desktop_gpui/src/native_i18n.rs`, or GPUI does not have its sentences.
