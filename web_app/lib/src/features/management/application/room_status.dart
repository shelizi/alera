import 'dart:async';
import 'dart:math';

import 'package:alera_management/alera_management.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/management/domain/room_alert.dart';
import 'package:alera_web/src/features/workbench/application/agent_alerts.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'room_status.g.dart';

/// Who works in the group chat and what is new there, also while it is closed.
/// Asked again only when the Host says that something changed. Null without
/// access.
@riverpod
class RoomStatus extends _$RoomStatus {
  /// An answer in progress changes several times a second.
  static const _settle = Duration(milliseconds: 400);

  bool _asking = false;
  bool _again = false;

  @override
  ManagementRoomState? build(String runtimeId) {
    final access = managementAccessProvider(runtimeId);
    final connected = ref.watch(access.select((scope) => scope.connected));
    final hasAccess = ref.watch(access.select((scope) => scope.access != null));
    if (!hasAccess) return null;
    Timer? soon;
    final changes = ref.read(access.notifier).roomChanges.listen((_) {
      soon ??= Timer(_settle, () {
        soon = null;
        unawaited(_ask());
      });
    });
    ref.onDispose(() {
      soon?.cancel();
      unawaited(changes.cancel());
    });
    if (connected) unawaited(Future.microtask(_ask));
    return stateOrNull;
  }

  Future<void> _ask() async {
    if (!ref.mounted) return;
    if (_asking) {
      _again = true;
      return;
    }
    final access = managementAccessProvider(runtimeId);
    final management = ref.read(access.notifier);
    if (!ref.read(access).connected || !management.supportsRoom) return;
    _asking = true;
    try {
      final (_, room) = await management.client.rooms();
      if (ref.mounted && ref.read(access).access != null) state = room;
    } on Object {
      // The next change asks again.
    } finally {
      _asking = false;
      if (_again) {
        _again = false;
        unawaited(_ask());
      }
    }
  }
}

/// What the pinned group chat counts: new messages, or the workers that wait
/// for the user when those are more.
@riverpod
int roomBadge(Ref ref, String runtimeId) {
  final room = ref.watch(roomStatusProvider(runtimeId));
  if (room == null) return 0;
  return max(
    room.unread,
    room.people.workers.where((worker) => worker.state == .needsInput).length,
  );
}

/// Tells the user about workers that ended without a report while they look
/// elsewhere. No Agent status says so.
@riverpod
void roomAlerts(Ref ref, String runtimeId) {
  final port = ref.watch(agentAlertPortProvider);
  final tracker = RoomAlertTracker();
  ref.listen(roomStatusProvider(runtimeId), (_, room) {
    if (room == null) return;
    final due = tracker.look(room.people.workers);
    if (!ref.read(agentAlertChoicesProvider).needsYou || port.isWatched) return;
    for (final worker in due) {
      port.show(
        roomAlertOf(worker, ref.translateAlert),
        onOpen: () {
          if (!ref.mounted) return;
          ref
              .read(openChatsProvider(runtimeId).notifier)
              .open(OpenChats.roomId);
        },
      );
    }
  }, fireImmediately: true);
}
