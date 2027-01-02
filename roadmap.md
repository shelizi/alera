# Alera Roadmap

This status applies to desktop 0.91.74, Android 0.68.1, and Runtime Host 1.37.7. See the [to-do list](todo.md) for what is next and what comes later.

| Area | Current status |
|---|---|
| Group Chat and lead | Available. Dispatch work to local agents, track it on cards, answer questions, check reports, and accept assignments. The Host keeps standing rules, to-dos, and reminders. [Group Chat](docs/classic-bots-v1.md#group-chat) |
| Quota and provider selection | Available for supported providers. The lead can read quota windows and estimates, follow a configured dispatch order, and fail over according to the lead order. [Agent quotas](docs/agent-quotas.md) |
| Branch integration | Available. Merge batches track verification, review, and test checks against branch tips. The workbench also provides diffs, staging, and conflict resolution. [Merge batches](docs/management-agent-bots.md#merge-batches) |
| Desktop workbench | Available on Windows x64 and Apple silicon macOS. Linux can run from source. The desktop includes Git worktrees, Host-backed terminals, local editing and language navigation, and an Editor Assistant. [Desktop workbench](readme.md#desktop-workbench) |
| Remote work | Available through a self-hosted server and approved computers. Supported Hosts can dispatch to a chosen remote computer, send follow-ups, and review shared results. [Peer access](docs/peer-access.md) |
| Android and browser | Android is published. The browser client is a self-hosted prototype. Management actions depend on Host capabilities and paired-device permissions. No iOS app is published. [Android](mobile/readme.md) · [Browser](web_app/readme.md) |
| External agents | Trial and off by default. A self-hosted server and explicitly shared projects are required. [External agents](docs/external-agents.md) |
| Native GPUI desktop | Experimental source tree. No public release. |

The next work focuses on making review and chat easier to use, keeping work moving when quotas run low, improving self-hosted account administration, and bringing iOS up to Android parity. Later work covers dependent tasks and coordinating capacity across computers. [Next and later](todo.md)
