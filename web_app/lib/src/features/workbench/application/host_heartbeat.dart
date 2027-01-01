import 'dart:async';

import 'package:alera_mobile/remote_client.dart';

/// Notices a connection that stopped answering. A browser can keep a dead
/// socket open for minutes after sleep or a change of network, and nothing
/// else says so.
class HostHeartbeat({
  required final MobileRuntimeClient _client,

  /// The connection is given up. Called once.
  required final void Function() _onSilent,
}) {
  static const interval = Duration(seconds: 20);

  /// How long the second check waits. A busy Host or a slow network answers
  /// late, and giving up on it shows the user as offline.
  static const patience = Duration(seconds: 12);

  Timer? _timer;
  bool _checking = false;
  bool _hidden = false;
  bool _stopped = false;

  void start() => _arm();

  /// A hidden page asks nothing: the browser delays its timers anyway.
  void pause() {
    _hidden = true;
    _timer?.cancel();
  }

  /// The page is seen again. The socket may have died meanwhile, so this check
  /// does not wait long.
  void wake() {
    _hidden = false;
    unawaited(_check(quick: true));
  }

  /// The socket may belong to the network that was left. A hidden page waits
  /// until it is seen again.
  void networkRestored() {
    if (!_hidden) unawaited(_check(quick: true));
  }

  void stop() {
    _stopped = true;
    _timer?.cancel();
  }

  void _arm() {
    _timer?.cancel();
    if (_stopped || _hidden) return;
    _timer = Timer(interval, () => unawaited(_check()));
  }

  Future<void> _check({bool quick = false}) async {
    if (_checking || _stopped) return;
    _checking = true;
    _timer?.cancel();
    final before = _client.lastActivityAt;
    try {
      try {
        await _client.probeConnection();
      } on TimeoutException {
        // One lost or late reply is not a dead connection.
        if (_stopped) return;
        await (quick
            ? _client.probeConnection()
            : _client.probeConnection(patience));
      }
    } on Object catch (error) {
      // Replies wait behind terminal output on a slow path, so the path works
      // as long as anything arrives. A refused request proves it as well.
      final arriving =
          error is TimeoutException &&
          _client.isConnectionUsable &&
          _client.lastActivityAt != before;
      if (!_stopped &&
          !arriving &&
          isHostReachabilityFailure(normalizeHostConnectionError(error))) {
        stop();
        _onSilent();
      }
    } finally {
      _checking = false;
      _arm();
    }
  }
}
