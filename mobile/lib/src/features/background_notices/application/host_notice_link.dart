import 'dart:async';

import 'package:alera_mobile/src/features/background_notices/application/awake_hold.dart';
import 'package:alera_mobile/src/features/background_notices/application/host_notice_feed.dart';
import 'package:alera_mobile/src/features/background_notices/domain/room_notice.dart';
import 'package:alera_mobile/src/features/runtime/domain/connection_attempt.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:logging/logging.dart';

/// The connection of the app itself, which its pages share.
abstract interface class SharedHostConnection {
  /// Keeps it open and reports each usable client, and null when there is none.
  void Function() watch(void Function(MobileRuntimeClient? client) changed);

  /// Whether a request, such as an upload, still waits for its answer.
  bool get isBusy;

  /// Closes it. It opens again when the app returns to the foreground.
  Future<void> release();
}

/// Follows the notices of one Host. While the app is in front it uses the
/// connection of the pages. In the background it has one of its own that
/// carries nothing else, so a Terminal is left as when the app is closed. The
/// relay allows one connection per phone, so there are never two.
class HostNoticeLink {
  static const _shortWait = Duration(seconds: 10);
  static const _stable = Duration(seconds: 30);

  HostNoticeLink({
    required this.hostId,
    required this.feed,
    required this.shared,
    required this.open,
    required this.awake,
    required this.changed,
    this.retries = const [
      Duration(seconds: 2),
      Duration(seconds: 10),
      Duration(seconds: 30),
      Duration(minutes: 1),
      Duration(minutes: 2),
      Duration(minutes: 5),
    ],
    this.probeEvery = const Duration(minutes: 4),
    this.busyLook = const Duration(seconds: 5),
    this.longestBusy = const Duration(minutes: 10),
  });

  final String hostId;
  final HostNoticeFeed feed;
  final SharedHostConnection shared;

  /// Opens and authenticates another connection, directly or by the relay.
  final Future<MobileRuntimeClient> Function(ConnectionAttempt attempt) open;
  final AwakeHold awake;
  final void Function() changed;
  final List<Duration> retries;
  final Duration probeEvery;
  final Duration busyLook;
  final Duration longestBusy;

  final _log = Logger('HostNoticeLink');
  void Function()? _unwatch;
  MobileRuntimeClient? _client;
  MobileRuntimeClient? _own;
  StreamSubscription<(Object, StackTrace?)>? _failures;
  Timer? _timer;
  Future<void>? _opening;
  ConnectionAttempt? _attempt;
  Future<void>? _closing;
  int _failed = 0;
  Stopwatch _connected = Stopwatch();

  /// Another number ends whatever was going on before.
  int _turn = 0;
  bool _background = false;

  /// The pages give their connection up right now.
  bool _leaving = false;
  bool _disposed = false;

  /// The Host cannot list its notices, so nothing keeps a connection to it.
  bool get needsUpdate => _needsUpdate;
  bool _needsUpdate = false;

  bool get isConnected => _client?.isConnectionUsable ?? false;

  void start({required bool background}) =>
      background ? unawaited(toBackground()) : toForeground();

  void toForeground() {
    if (_disposed || (!_background && _unwatch != null)) return;
    final before = _unwatch;
    _background = false;
    _leaving = false;
    _attempt?.cancel();
    unawaited(_closeOwn());
    // Also when it is watched still, because it may not change again.
    _unwatch = shared.watch(_useShared);
    before?.call();
  }

  void _useShared(MobileRuntimeClient? client) {
    if (_disposed || _own != null || (_leaving && client != null)) return;
    unawaited(_use(client, only: false));
  }

  /// The pages want their connection, so the one of the background goes
  /// first.
  Future<void> yieldToPages() async {
    if (_disposed) return;
    toForeground();
    await _opening;
    await _closing;
  }

  Future<void> toBackground() async {
    if (_disposed || _background) return;
    _background = true;
    final turn = ++_turn;
    final busy = Stopwatch()..start();
    // An upload began on a page and is not cut off.
    while (shared.isBusy && busy.elapsed < longestBusy) {
      await Future<void>.delayed(busyLook);
      if (turn != _turn || _disposed) return;
    }
    _leaving = true;
    try {
      unawaited(_use(null, only: false));
      // Watched until then, or it would close without telling when.
      await shared.release();
    } finally {
      _leaving = false;
    }
    if (turn != _turn || _disposed) return;
    _unwatch?.call();
    _unwatch = null;
    _failed = 0;
    await _connect();
  }

  /// Checks the connection, or tries again without waiting any longer.
  Future<void> look() async {
    if (_disposed || !_background || _unwatch != null) return;
    final own = _own;
    if (own == null) {
      _failed = 0;
      return _connect();
    }
    await awake.during(() => _probe(own));
    if (identical(own, _own)) await feed.read();
  }

  Future<void> _connect() {
    if (_opening case final opening?) return opening;
    final turn = _turn;
    return _opening = awake.during(() => _open(turn)).whenComplete(() {
      _opening = null;
      // The app was in front for a moment, which ended that attempt.
      if (turn != _turn && _background && _unwatch == null && !_disposed) {
        unawaited(_connect());
      }
    });
  }

  Future<void> _open(int turn) async {
    _timer?.cancel();
    await _closing;
    if (turn != _turn || _disposed) return;
    final attempt = _attempt = ConnectionAttempt();
    try {
      final client = await attempt.run(() => open(attempt));
      if (turn != _turn || _disposed) {
        await client.dispose();
        return;
      }
      if (!_supports(client)) {
        await client.dispose();
        if (turn != _turn || _disposed) return;
        changed();
        _failed = retries.length;
        _retryLater();
        return;
      }
      _own = client;
      _failures = client.connectionFailures.listen(
        (failure) => _lost(client, failure.$1),
        onDone: () => _lost(client, const RuntimeConnectionLost()),
      );
      if (!client.isConnectionUsable) {
        _lost(client, const RuntimeConnectionLost());
        return;
      }
      _connected = Stopwatch()..start();
      _armProbe(client);
      await _use(client, only: true);
    } on Object catch (error, stackTrace) {
      if (turn != _turn || _disposed) return;
      _log.info('no background connection to $hostId', error, stackTrace);
      _retryLater();
    } finally {
      attempt.finish();
      if (identical(_attempt, attempt)) _attempt = null;
    }
  }

  Future<void> _use(MobileRuntimeClient? client, {required bool only}) async {
    if (identical(client, _client)) return;
    _client = client;
    if (client != null) _supports(client);
    changed();
    if (client == null) {
      feed.leave();
    } else {
      await feed.follow(client, only: only);
    }
  }

  bool _supports(MobileRuntimeClient client) {
    _needsUpdate = !client.runtimeCapabilities.contains(
      mobileRoomNoticesCapability,
    );
    return !_needsUpdate;
  }

  void _lost(MobileRuntimeClient client, Object error) {
    if (!identical(client, _own)) return;
    _log.info('the background connection to $hostId ended', error);
    // One that ends at once says as little for the next as one that failed.
    if (_connected.elapsed >= _stable) _failed = 0;
    // Two that push each other out would never end.
    if (error is RuntimeConnectionReplaced) _failed = retries.length;
    unawaited(_closeOwn(turn: false));
    _retryLater();
  }

  void _retryLater() {
    _timer?.cancel();
    final wait = retries[_failed.clamp(0, retries.length - 1)];
    _failed += 1;
    final timer = _timer = Timer(wait, () => unawaited(_connect()));
    if (wait > _shortWait) return;
    // The relay ends a connection after two minutes unless the phone renews it,
    // which one that sleeps cannot do. What it closes also wakes the phone, so
    // it stays awake until there is another.
    unawaited(
      awake.during(() async {
        while (timer.isActive) {
          await Future<void>.delayed(const Duration(milliseconds: 250));
        }
      }),
    );
  }

  void _armProbe(MobileRuntimeClient client) {
    _timer?.cancel();
    _timer = Timer(probeEvery, () => unawaited(_probe(client)));
  }

  Future<void> _probe(MobileRuntimeClient client) async {
    try {
      await client.probeConnection();
    } on TimeoutException catch (error) {
      _lost(client, error);
      return;
    } on Object {
      // An answer that refuses the question still came over the connection.
      if (!client.isConnectionUsable) {
        return _lost(client, const RuntimeConnectionLost());
      }
    }
    if (identical(client, _own)) _armProbe(client);
  }

  Future<void> _closeOwn({bool turn = true}) async {
    if (turn) _turn += 1;
    _timer?.cancel();
    final own = _own;
    if (own == null) return;
    _own = null;
    unawaited(_failures?.cancel());
    _failures = null;
    unawaited(_use(null, only: true));
    final before = _closing;
    late final Future<void> closing;
    closing =
        Future.wait([
          ?before,
          // Never while the client still reports that it lost its connection.
          Future<void>.microtask(own.dispose),
        ]).whenComplete(() {
          if (identical(_closing, closing)) _closing = null;
        });
    _closing = closing;
    await closing;
  }

  Future<void> dispose() async {
    if (_disposed) return;
    _unwatch?.call();
    _unwatch = null;
    feed.leave();
    _attempt?.cancel();
    final closing = _closeOwn();
    _disposed = true;
    _client = null;
    await closing;
  }
}
