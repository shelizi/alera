# Agent usage in GPUI

Open the quota panel and choose **Open Usage**. The window remembers the
selected 7, 30 or 90 day period until it closes. A matching CLI and a
running Runtime Host are required. Refreshing a period keeps its last
successful result visible. Changing periods clears the previous result.

Daily bars show processed tokens, oldest first. Hover for date, token count
and estimated cost. The list below shows those days newest first. Missing
dates represent no recorded activity. Check the incomplete-source warning
before interpreting an empty date as no usage.

Cached input share uses all input tokens, including cache creation, as its
denominator. Session counts sum per-source distinct sessions. Savings and
costs are estimates. Metrics unavailable from older CLIs are hidden.
The CLI passes aggregated day and provider totals without raw account,
model, session or transcript identifiers.
