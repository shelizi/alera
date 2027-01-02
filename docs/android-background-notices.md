# Background Notices On Android

The Android app can stay connected to the paired computers while nobody looks at it and tell its user what happened in the group chat. It uses the same connection as the app itself: directly, or through the relay of the account when the computer cannot be reached. Nothing passes through Google or Firebase. iOS does not offer it, because iOS ends such a connection. An iPhone only tells what arrives while the app is open and, when it returns, what was missed (**Settings > Notifications**, `ForegroundNoticeConnection`). The user turns it on in **Settings > Background Notifications**. Turned off, there is no service, no connection and no timer.

## What Is Told

| Kind | When | Setting |
| --- | --- | --- |
| `done` | The work of an Agent is `reported` | Finished Or Failed Work |
| `failed` | It is `failed`, `lost` or `uncertain` | Finished Or Failed Work |
| `question` | It is `needsInput`, or a Bot asks in the group chat | Questions |
| `reply` | A Bot answers in the group chat | Replies |

Progress and the steps of an answer are never told. Agents the user opened directly are included only once they were added to the group chat.

## The Host

`roomNotices` (`room_notice_store.rs`) holds one row per message worth a notice, written in the transaction that posts the message. Its `sequence` never repeats, so a phone that knows the last one it told misses nothing and tells nothing twice. The words are read from the message itself, so a deleted message leaves no notice.

`mobile.management.roomNotices` takes `after` and `only` and returns `latest`, up to 50 `items` and the number of `earlier` ones. Without `after`, or with one the Host does not know, there are no items: a new phone begins now. `settled` marks what was read on another device or no longer waits for an answer. The access to management is checked for every request. A client that asked once gets `roomNoticesChanged` with the newest number until it asks again. With `only` it hears nothing else, so a sleeping phone is not woken by terminals and lists. The capability is `mobileRoomNoticesV1`, which is additive.

## The Phone

`NoticeConnectionService` is a foreground service of the type `connectedDevice`. `dataSync` and `mediaProcessing` end after six hours a day and `shortService` after three minutes; `connectedDevice` has no limit and covers devices reached over the network. It shows one lasting, silent notification with the state of the connection. The service keeps the Flutter engine when the screen is closed, and starts one without a screen after a restart of the phone, an update, or when Android ended the app. `main.dart` then starts only `BackgroundNotices` and shows the app once there is a screen. There is one engine at any time.

The relay keeps one connection per phone, so the pages and the background never hold one each. In front the notices come over the connection of the pages. Thirty seconds after the app was left it is closed, unless a request such as an upload still runs, and `HostNoticeLink` opens its own. No Terminal is attached there, so a PTY gets its size back as when the app is closed. When the app returns, `HostConnectionController` waits until the other connection is gone.

A lost connection is tried again after 2 seconds and then less often, up to every 5 minutes. A new network and an alarm about every 10 minutes ask at once, because the timers of an app stand still while the phone sleeps. The relay ends a connection after 2 minutes unless the phone renews it, which a sleeping phone cannot do. The end of the connection wakes the phone, which opens the next one, so the relay costs more battery than a direct connection.

More than three notices at once become one that leads to the open question, or else to the newest message. Nothing is shown while the group chat of that computer is on the screen, and opening it removes its notifications. A locked phone shows who has news and not what was said, unless the user allows it: the notification is posted without the words and gets them when the phone is unlocked. Android hides private notifications only when its own setting says so, so this does not rely on it.

## Limits

- A phone may still stop the service to save battery. The settings page offers to exempt Alera from battery optimization, and some manufacturers have another switch of their own.
- After **Force Stop** in the settings of Android nothing runs until the app is opened again.
- An older Host has no list. The settings page says which computer needs an update, and no connection to it is kept.
