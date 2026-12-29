import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/background_notices/domain/background_notice_settings.dart';
import 'package:alera_mobile/src/features/background_notices/domain/room_notice.dart';
import 'package:alera_mobile/src/features/background_notices/domain/room_notice_text.dart';
import 'package:alera_mobile/src/features/background_notices/infra/room_notice_board.dart';
import 'package:alera_mobile/src/features/push_notifications/domain/push_navigation_intent.dart';
import 'package:flutter/widgets.dart' show Locale;

typedef _Shown = ({
  String hostId,
  RoomNotification Function({required bool hidden, bool quiet}) of,
});

/// Decides what becomes a notification and what it says. A locked phone shows
/// who has news and never what was said, unless the user wants it.
class RoomNoticePresenter {
  RoomNoticePresenter({
    required this.board,
    required this.settings,
    required this.locale,
    required this.isLocked,
    required this.isSeen,
  });

  /// More than this at once become one notification.
  static const most = 3;

  final RoomNoticeBoard board;
  final BackgroundNoticeSettings Function() settings;
  final Locale Function() locale;
  final Future<bool> Function() isLocked;

  /// Whether the group chat of this Host is on the screen.
  final bool Function(String hostId) isSeen;

  final _shown = <int, _Shown>{};

  Future<void> receive(
    String hostId,
    String runtimeId,
    RoomNoticePage page,
  ) async {
    final wanted = [
      for (final notice in page.items)
        if (!notice.settled && settings().wants(notice.kind)) notice,
    ];
    if (wanted.isEmpty || isSeen(hostId)) return;
    final hidden = !settings().textWhenLocked && await isLocked();
    if (wanted.length + page.earlier <= most) {
      for (final notice in wanted) {
        await _show(hostId, hidden, _one(hostId, runtimeId, notice));
      }
      return;
    }
    await _show(hostId, hidden, _many(hostId, runtimeId, wanted, page.earlier));
  }

  PushNavigationIntent _intent(String runtimeId, RoomNotice notice) =>
      PushNavigationIntent(
        runtimeId: runtimeId,
        eventKind: .roomNotice,
        messageId: notice.messageId,
      );

  RoomNotification Function({required bool hidden, bool quiet}) _one(
    String hostId,
    String runtimeId,
    RoomNotice notice,
  ) =>
      ({required hidden, quiet = false}) => RoomNotification(
        id: roomNotificationId('$hostId/${notice.about}'),
        title: roomNoticeTitle(locale(), notice),
        body: hidden
            ? hiddenRoomNoticeText(locale())
            : roomNoticeText(locale(), notice),
        intent: _intent(runtimeId, notice),
        at: notice.createdAt,
        quiet: quiet,
      );

  RoomNotification Function({required bool hidden, bool quiet}) _many(
    String hostId,
    String runtimeId,
    List<RoomNotice> notices,
    int earlier,
  ) {
    // What waits for the user comes before what is only news.
    final first =
        notices.where((notice) => notice.kind == .question).lastOrNull ??
        notices.last;
    return ({required hidden, quiet = false}) => RoomNotification(
      id: roomNotificationId('$hostId/many'),
      title: translateMobile(locale(), '{count} new messages in Alera', {
        'count': earlier > 0 ? '${notices.length}+' : notices.length,
      }),
      body: roomNoticeCounts(locale(), notices),
      intent: _intent(runtimeId, first),
      at: notices.last.createdAt,
      quiet: quiet,
    );
  }

  Future<void> _show(
    String hostId,
    bool hidden,
    RoomNotification Function({required bool hidden, bool quiet}) of,
  ) async {
    final notification = of(hidden: hidden);
    _shown.remove(notification.id);
    _shown[notification.id] = (hostId: hostId, of: of);
    while (_shown.length > 50) {
      _shown.remove(_shown.keys.first);
    }
    await board.show(notification);
  }

  /// Takes the words away when the phone is locked, and brings them back.
  Future<void> lockChanged(bool locked) async {
    if (_shown.isEmpty || settings().textWhenLocked) return;
    final there = await board.shown();
    _shown.removeWhere((id, _) => !there.contains(id));
    for (final shown in [..._shown.values]) {
      await board.show(shown.of(hidden: locked, quiet: true));
    }
  }

  /// The user reads the chat itself.
  Future<void> clear(String hostId) async {
    final ids = [
      for (final MapEntry(:key, :value) in _shown.entries)
        if (value.hostId == hostId) key,
    ];
    for (final id in ids) {
      _shown.remove(id);
      await board.cancel(id);
    }
  }
}

/// The same in every run of the app, so a notice replaces itself.
int roomNotificationId(String of) {
  var hash = 0x811c9dc5;
  for (final unit in of.codeUnits) {
    hash = ((hash ^ unit) * 0x01000193) & 0xffffffff;
  }
  return hash & 0x7fffffff;
}
