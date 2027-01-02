import 'dart:async';

import 'package:alera_mobile/src/features/background_notices/domain/background_notice_settings.dart';
import 'package:alera_mobile/src/features/background_notices/infra/background_notice_store.dart';
import 'package:alera_mobile/src/features/background_notices/infra/notice_connection_service.dart';
import 'package:alera_mobile/src/features/background_notices/infra/room_notice_board.dart';

/// A phone as far as background notices need one, an Android one unless
/// [staysConnected] is turned off.
class FakeNoticePhone
    implements NoticeConnectionService, RoomNoticeBoard, BackgroundNoticeStore {
  @override
  bool staysConnected = true;
  bool permits = true;
  bool starts = true;
  bool locked = false;
  bool running = false;
  final lookRequests = StreamController<void>.broadcast();
  final lockChanges = StreamController<bool>.broadcast();
  final newScreens = StreamController<void>.broadcast();

  BackgroundNoticeSettings saved = const BackgroundNoticeSettings();
  final cursors = <String, int>{};

  /// Everything that was shown, the newest last.
  final posted = <RoomNotification>[];

  /// What is still there, by its number.
  final visible = <int, RoomNotification>{};
  String status = '';

  @override
  bool get isSupported => true;
  @override
  Stream<void> get looks => lookRequests.stream;
  @override
  Stream<bool> get locks => lockChanges.stream;
  @override
  Stream<void> get screens => newScreens.stream;
  @override
  Future<bool> beganHidden() async => false;
  @override
  Future<bool> enable() async => running = starts;
  @override
  Future<void> disable() async => running = false;
  @override
  Future<void> describe({
    required String channel,
    required String title,
    required String text,
  }) async => status = '$title: $text';
  @override
  Future<bool> isLocked() async => locked;
  @override
  Future<bool> isUnrestricted() async => false;
  @override
  Future<bool> askUnrestricted() async => true;
  @override
  Future<void> hold(Duration time) async {}

  @override
  Future<bool> requestPermission() async => permits;
  @override
  Future<bool> isPermitted() async => permits;
  @override
  Future<void> name({
    required String channel,
    required String description,
  }) async {}
  @override
  Future<void> show(RoomNotification notification) async {
    posted.add(notification);
    visible[notification.id] = notification;
  }

  @override
  Future<void> cancel(int id) async => visible.remove(id);
  @override
  Future<Set<int>> shown() async => {...visible.keys};

  @override
  Future<BackgroundNoticeSettings> settings() async => saved;
  @override
  Future<void> saveSettings(BackgroundNoticeSettings settings) async =>
      saved = settings;
  @override
  Future<int?> told(String hostId) async => cursors[hostId];
  @override
  Future<void> saveTold(String hostId, int? sequence) async =>
      sequence == null ? cursors.remove(hostId) : cursors[hostId] = sequence;
}
