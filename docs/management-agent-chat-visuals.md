# Diagrams And Cards In Chats

A management chat draws two kinds of fenced blocks. Both are part of the message
text, so no message data changes and no new send tool exists. A block is drawn
only after it has ended.

## Mermaid Diagrams

Blocks with the language `mermaid`, `mmd` or `merman` are drawn as pictures.
Eight of them are drawn per message.

- The Runtime Host draws them in a short-lived child process of `alera` with a
  time limit, a memory limit and an empty environment. GPUI starts the same
  process itself. The apps never run a diagram engine of their own.
- Limits: 16 KiB of source, 512 KiB of SVG, 3 seconds, two drawings at once. The
  Host lets 16 more wait and refuses further ones.
- Only `invalid` and `tooLarge` are remembered for good. After a timeout or a
  child that did not answer, the source is tried again 30 seconds later, and
  after three tries in a row not for 10 minutes. Apps also try again when they
  reconnect.
- Phone and web apps ask only a Host with the capability `chatDiagramsV1`.
  Without a picture the source is shown.

## alera-card

A block with the language `alera-card` holds one JSON object. Put `text` first,
so that an older version, which shows the JSON, begins with readable words.

| Field | Required | Meaning |
|---|---|---|
| `text` | yes | One to three sentences of plain text |
| `v` | yes | `1` |
| `type` | yes | `table`, `progress`, `compare`, `stats` or `steps` |
| `title` | no | Heading |

```json
{"text":"Two branches checked","v":1,"type":"table","columns":["branch","result"],"rows":[["a","passed"]]}
{"text":"3 of 5 merged","v":1,"type":"progress","items":[{"label":"Build","value":60,"state":"ok"}]}
{"text":"A is smaller","v":1,"type":"compare","options":["A","B"],"rows":[{"label":"Size","values":["2 MB","5 MB"],"best":0}]}
{"text":"718 tests passed","v":1,"type":"stats","items":[{"label":"Passed","value":"718","note":"+6","state":"ok"}]}
{"text":"Step 2 of 2 runs","v":1,"type":"steps","items":[{"label":"Write","state":"ok"},{"label":"Build","detail":"waiting"}]}
```

`state` is `ok`, `warn`, `error` or `none`. All strings are plain text.

Limits: 8 KiB a block, eight cards a message (counted apart from diagrams), a
table of 8 columns and 50 rows, a comparison of 4 options and 20 rows, 12 items
of progress or stats, 30 steps, 200 characters a string (500 for `text` and
`detail`). A card over a limit or of an unknown version or type shows its title
and text with the source on demand. A block that is not JSON stays code. JSON
nested deeper than 127 levels or with half a surrogate pair counts as not JSON.

What an Agent writes on a card was not checked by Alera. A card is labelled
`From the Agent` and has no badges, filled areas, buttons or rows to press, so
that it cannot pass for a confirmation card or an approval.

Where no card is drawn, such as notices, lists, quotes and copied messages, the
title and the text stand in place of the JSON.

The Rust and Dart readers are held to the same cases in
`rust/alera-core/src/chat_card/cases.json` and `words.json`.

## alera.card_format

A read-only management tool without arguments that returns the format above. The
MCP server beside the Agent answers it without the Host, so the text is read only
when an Agent wants a card. The server instructions name `alera-card` in one
short sentence; a chat without management tools does not see it.
