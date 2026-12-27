import 'dart:async';
import 'dart:math' as math;

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management/alera_management.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'management_room_badge.g.dart';

/// What the pinned group chat counts: new messages, or the workers that wait
/// for the user when those are more. Asked again only when the Host says that
/// something changed.
@Riverpod(keepAlive: true)
class ManagementRoomBadge extends _$ManagementRoomBadge {
  Timer? _soon;
  bool _asking = false;
  bool _again = false;

  @override
  int build() {
    final host = ref.watch(runtimeHostClientProvider);
    final events = host.runtimeEvents.listen((event) {
      if (event.name == 'roomsChanged' ||
          event.name == aleraRuntimeHostConnectedEvent) {
        // An answer in progress changes several times a second.
        _soon ??= Timer(const Duration(milliseconds: 400), () {
          _soon = null;
          unawaited(_ask(host));
        });
      }
    });
    ref.onDispose(() {
      _soon?.cancel();
      _soon = null;
      unawaited(events.cancel());
    });
    unawaited(Future<void>.value().then((_) => _ask(host)));
    return 0;
  }

  Future<void> _ask(RuntimeHostClient host) async {
    if (!ref.mounted) return;
    if (_asking) {
      _again = true;
      return;
    }
    _asking = true;
    try {
      final (_, room) = await ManagementAgentClient(host.runtimeRequest)
          .rooms();
      if (!ref.mounted ||
          !identical(host, ref.read(runtimeHostClientProvider))) {
        return;
      }
      state = managementRoomBadgeCount(room);
    } catch (_) {
      // An older or unreachable Host counts nothing new.
    } finally {
      _asking = false;
      if (_again) {
        _again = false;
        unawaited(_ask(host));
      }
    }
  }
}

int managementRoomBadgeCount(ManagementRoomState? room) => room == null
    ? 0
    : math.max(
        room.unread,
        room.people.workers
            .where(
              (worker) => worker.state == ManagementAssignmentState.needsInput,
            )
            .length,
      );
