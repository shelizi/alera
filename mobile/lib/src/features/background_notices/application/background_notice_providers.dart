import 'package:alera_mobile/src/features/background_notices/application/background_connections.dart';
import 'package:alera_mobile/src/features/background_notices/application/rooms_in_view.dart';
import 'package:alera_mobile/src/features/background_notices/infra/background_notice_store.dart';
import 'package:alera_mobile/src/features/background_notices/infra/foreground_notice_connection.dart';
import 'package:alera_mobile/src/features/background_notices/infra/notice_connection_service.dart';
import 'package:alera_mobile/src/features/background_notices/infra/room_notice_board.dart';
import 'package:flutter/foundation.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'background_notice_providers.g.dart';

@Riverpod(keepAlive: true)
NoticeConnectionService noticeConnectionService(Ref ref) {
  if (defaultTargetPlatform != TargetPlatform.iOS) {
    return AndroidNoticeConnectionService();
  }
  final service = ForegroundNoticeConnection();
  ref.onDispose(service.dispose);
  return service;
}

@Riverpod(keepAlive: true)
BackgroundNoticeStore backgroundNoticeStore(Ref ref) =>
    DeviceBackgroundNoticeStore();

@Riverpod(keepAlive: true)
RoomNoticeBoard roomNoticeBoard(Ref ref) => LocalRoomNoticeBoard();

@Riverpod(keepAlive: true)
RoomsInView roomsInView(Ref ref) => RoomsInView();

@Riverpod(keepAlive: true)
BackgroundConnections backgroundConnections(Ref ref) => BackgroundConnections();

/// How long the pages keep their connection after the app was left. Most
/// people who switch to another app come back at once.
@riverpod
Duration backgroundNoticeDelay(Ref ref) => const Duration(seconds: 30);
