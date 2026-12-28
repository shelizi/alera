import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_mobile/src/features/management_agent/domain/mobile_management_policy.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_room_unread.g.dart';

/// New messages in the group chat, as the Host counts them for every device.
/// Asked again only when the Host says that something changed, and not while
/// nobody sees the number, such as above a terminal.
@riverpod
class MobileRoomUnread extends _$MobileRoomUnread {
  final _copies = ManagementRoomCopies();
  Timer? _soon;
  bool _asking = false;
  bool _again = false;
  bool _hidden = false;
  bool _missed = false;
  int _epoch = 0;

  @override
  int build(String hostId) {
    final epoch = ++_epoch;
    _again = _missed = _hidden = false;
    _copies.forget();
    final connection = ref.watch(hostConnectionControllerProvider(hostId));
    final host = connection.value;
    if (connection.isLoading || connection.hasError || host == null) {
      // The number stays while the connection is replaced.
      return stateOrNull ?? 0;
    }
    if (!host.runtimeCapabilities.contains(mobileRoomsCapability)) return 0;
    final client = ManagementAgentClient.mobile(
      (type, payload, timeout) => host.request(type, payload, timeout),
    );
    final events = host.events.listen((event) {
      if (event.name != 'roomsChanged') return;
      if (_hidden) {
        _missed = true;
        return;
      }
      // An answer in progress changes several times a second.
      _soon ??= Timer(const Duration(milliseconds: 400), () {
        _soon = null;
        unawaited(_ask(client, epoch));
      });
    }, onError: (Object _) {});
    ref
      ..onCancel(() => _hidden = true)
      ..onResume(() {
        _hidden = false;
        if (_missed) unawaited(_ask(client, epoch));
      })
      ..onDispose(() {
        _soon?.cancel();
        _soon = null;
        unawaited(events.cancel());
      });
    unawaited(Future<void>.value().then((_) => _ask(client, epoch)));
    return stateOrNull ?? 0;
  }

  Future<void> _ask(ManagementAgentClient client, int epoch) async {
    if (!ref.mounted || epoch != _epoch) return;
    if (_hidden) {
      _missed = true;
      return;
    }
    if (_asking) {
      _again = true;
      return;
    }
    _asking = true;
    _missed = false;
    try {
      final (rooms, all) = await client.rooms(_copies);
      if (!ref.mounted || epoch != _epoch) return;
      state = all?.unread ?? rooms.fold(0, (sum, room) => sum + room.unread);
    } on Object catch (error) {
      // Access that was taken back leaves nothing to count.
      if (ref.mounted &&
          epoch == _epoch &&
          !mobileManagementUnanswered(error)) {
        state = 0;
      }
    } finally {
      _asking = false;
      if (_again) {
        _again = false;
        unawaited(_ask(client, epoch));
      }
    }
  }
}
