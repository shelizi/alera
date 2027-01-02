import 'dart:convert';

import 'package:alera_mobile/src/features/push_notifications/domain/push_navigation_intent.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';

/// One notification of the group chat, ready to be shown.
class const RoomNotification({
  required final int id,
  required final String title,
  required final String body,
  required final PushNavigationIntent intent,

  /// When it happened, which may be long before it is shown.
  final DateTime? at,

  /// Shown again with other words. The phone stays silent.
  final bool quiet = false,
});

/// Where notifications of the group chat are shown.
abstract interface class RoomNoticeBoard {
  /// Asks the user when that is still open.
  Future<bool> requestPermission();
  Future<bool> isPermitted();
  Future<void> name({required String channel, required String description});
  Future<void> show(RoomNotification notification);
  Future<void> cancel(int id);

  /// What the user has neither opened nor swiped away.
  Future<Set<int>> shown();
}

class LocalRoomNoticeBoard implements RoomNoticeBoard {
  LocalRoomNoticeBoard([FlutterLocalNotificationsPlugin? plugin])
    : _plugin = plugin ?? FlutterLocalNotificationsPlugin();

  static const _channelId = 'alera_room';
  final FlutterLocalNotificationsPlugin _plugin;
  String _channel = 'Group chat';

  AndroidFlutterLocalNotificationsPlugin? get _android =>
      _plugin.resolvePlatformSpecificImplementation();

  IOSFlutterLocalNotificationsPlugin? get _ios =>
      _plugin.resolvePlatformSpecificImplementation();

  @override
  Future<bool> requestPermission() async =>
      await _android?.requestNotificationsPermission() ??
      await _ios?.requestPermissions(alert: true, sound: true) ??
      false;

  @override
  Future<bool> isPermitted() async =>
      await _android?.areNotificationsEnabled() ??
      (await _ios?.checkPermissions())?.isEnabled ??
      false;

  @override
  Future<void> name({
    required String channel,
    required String description,
  }) async {
    _channel = channel;
    await _android?.createNotificationChannel(
      AndroidNotificationChannel(
        _channelId,
        channel,
        description: description,
        importance: .high,
      ),
    );
  }

  @override
  Future<void> show(RoomNotification notification) => _plugin.show(
    id: notification.id,
    title: notification.title,
    body: notification.body,
    notificationDetails: NotificationDetails(
      android: AndroidNotificationDetails(
        _channelId,
        _channel,
        icon: 'ic_launcher_monochrome',
        importance: .high,
        priority: .high,
        category: .message,
        visibility: .private,
        when: notification.at?.millisecondsSinceEpoch,
        onlyAlertOnce: notification.quiet,
        styleInformation: BigTextStyleInformation(notification.body),
      ),
      iOS: DarwinNotificationDetails(
        threadIdentifier: _channelId,
        presentBanner: !notification.quiet,
        presentList: true,
        presentSound: !notification.quiet,
        presentBadge: false,
        interruptionLevel: notification.quiet ? .passive : .active,
      ),
    ),
    payload: jsonEncode(notification.intent.toJson()),
  );

  @override
  Future<void> cancel(int id) => _plugin.cancel(id: id);

  @override
  Future<Set<int>> shown() async => {
    for (final active in await _plugin.getActiveNotifications()) ?active.id,
  };
}
