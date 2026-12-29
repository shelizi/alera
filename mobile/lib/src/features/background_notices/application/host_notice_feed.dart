import 'dart:async';

import 'package:alera_mobile/src/features/background_notices/application/awake_hold.dart';
import 'package:alera_mobile/src/features/background_notices/domain/room_notice.dart';
import 'package:alera_mobile/src/features/background_notices/infra/background_notice_store.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:logging/logging.dart';

typedef RoomNoticeReceiver = Future<void> Function(RoomNoticePage page);

/// Reads what the group chat of one Host has to tell, over whichever
/// connection there is. The last number it handed on is stored, so a gap is
/// closed and nothing is told twice.
class HostNoticeFeed {
  HostNoticeFeed({
    required this.hostId,
    required this.store,
    required this.receive,
    required this.awake,
    this.retryAfter = const Duration(seconds: 30),
  });

  final String hostId;
  final BackgroundNoticeStore store;
  final RoomNoticeReceiver receive;
  final AwakeHold awake;
  final Duration retryAfter;

  MobileRuntimeClient? _client;
  bool _only = false;
  StreamSubscription<MobileRuntimeEvent>? _events;
  Timer? _retry;
  Future<void>? _reading;
  bool _again = false;
  int _failed = 0;

  /// [only] asks the Host for nothing but this, which saves the battery.
  Future<void> follow(MobileRuntimeClient client, {required bool only}) async {
    if (identical(client, _client)) return;
    leave();
    if (!client.runtimeCapabilities.contains(mobileRoomNoticesCapability)) {
      return;
    }
    _client = client;
    _only = only;
    _events = client.events.listen((event) {
      if (event.name == 'roomNoticesChanged') unawaited(read());
    }, onError: (Object _) {});
    await read();
  }

  void leave() {
    _client = null;
    _retry?.cancel();
    _retry = null;
    unawaited(_events?.cancel());
    _events = null;
  }

  /// Joins a reading in progress, which then looks once more.
  Future<void> read() {
    if (_reading case final reading?) {
      _again = true;
      return reading;
    }
    return _reading = awake.during(_read).whenComplete(() => _reading = null);
  }

  Future<void> _read() async {
    do {
      _again = false;
      final client = _client;
      if (client == null) return;
      _retry?.cancel();
      try {
        final told = await store.told(hostId);
        final page = RoomNoticePage.fromJson(
          await client.request('mobile.management.roomNotices', {
            'after': ?told,
            'only': _only,
          }),
        );
        // Another connection may have begun meanwhile. It asks from the same
        // place, so only one of them may hand this on.
        if (!identical(client, _client)) {
          _again = true;
          continue;
        }
        if (page.items.isNotEmpty) await receive(page);
        _failed = 0;
        if (page.latest != told) await store.saveTold(hostId, page.latest);
      } on Object catch (error, stackTrace) {
        if (!identical(client, _client)) {
          _again = true;
          continue;
        }
        Logger('HostNoticeFeed').warning(
          'could not read the notices of host $hostId',
          error,
          stackTrace,
        );
        if (client.isConnectionUsable) {
          // The Host may refuse this phone, which rarely changes soon.
          final wait = retryAfter * (1 << _failed.clamp(0, 6));
          _failed += 1;
          _retry = Timer(wait, () => unawaited(read()));
        }
        return;
      }
    } while (_again);
  }
}
