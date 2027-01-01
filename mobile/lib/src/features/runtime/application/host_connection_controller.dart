import 'dart:async';

import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/application/revoked_host_cleanup.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_retry_policy.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_revocation.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_retry_window.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_recovery_metrics.dart';
import 'package:alera_mobile/src/features/runtime/domain/repeated_log_gate.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_health.dart';
import 'package:alera_mobile/src/features/runtime/domain/connection_attempt.dart';

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/app/lifecycle/network_path_changes.dart';
import 'package:alera_mobile/src/features/background_notices/application/background_notice_providers.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_client_factory.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_restart_result.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache_provider.dart';
import 'package:flutter/widgets.dart';
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

export 'host_connection_reader.dart';

export 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart'
    show HostUnreachableException, RuntimeConnectionLost;

part 'host_connection_controller.g.dart';

const Duration _runtimeRestartReconnectDelay = Duration(milliseconds: 300);
const Duration _connectionCleanupTimeout = Duration(seconds: 2);

const _networkPathSettleDelay = Duration(milliseconds: 350);

Duration _defaultConnectionRetryDelay(
  int attempt,
  Object failure,
  bool immediate,
) => hostRetryDelay(attempt, failure, immediate: immediate);

final class HostConnectionTiming {
  const HostConnectionTiming({
    this.probeInterval = const Duration(seconds: 15),
    this.probeConfirmationDelay = const Duration(milliseconds: 250),
    this.confirmationTimeout = const Duration(seconds: 12),
    this.stableConnectionDuration = const Duration(seconds: 30),
    this.retryDelay = _defaultConnectionRetryDelay,
  });

  final Duration probeInterval;
  final Duration probeConfirmationDelay;

  /// How long the second check waits. A busy Host or a slow mobile network
  /// answers late, and giving up on it shows the user as offline.
  final Duration confirmationTimeout;
  final Duration stableConnectionDuration;
  final HostRetryDelay retryDelay;
}

// The controller owns the retry timer, including lifecycle and server limits.
// Riverpod must not launch a second, independent retry of build().
Duration? _disableHostProviderRetry(int retryCount, Object error) => null;

/// Owns the WebSocket connection to one paired runtime host. The client is
/// connected and authenticated before it is exposed. Transport failures recover
/// while the app is in the foreground, and leaving every host surface disposes
/// the client and stops retry work.
@Riverpod(retry: _disableHostProviderRetry)
class HostConnectionController extends _$HostConnectionController {
  HostConnectionController({
    HostConnectionTiming timing = const HostConnectionTiming(),
  }) : _timing = timing,
       _retryWindow = HostRetryWindow(retryDelay: timing.retryDelay);

  final HostConnectionTiming _timing;
  final HostRetryWindow _retryWindow;
  final Logger _logger = Logger('HostConnectionController');
  final _heartbeatLog = RepeatedLogGate();
  MobileRuntimeClient? _client;
  MobileTerminalReplayCache? _terminalReplayCache;
  StreamSubscription<(Object, StackTrace?)>? _closeSub;
  Timer? _retryTimer;
  final _recovery = HostRecoveryTracker();

  /// Why the last attempt needs a review. Shown while it is repeated, so the
  /// reason does not disappear every time.
  String? _refusal;

  /// Why this Host was cleared from the phone, until a connection works again.
  String? _withdrawn;
  HostConnectionHealth _lastHealth = const HostConnectionHealth();
  Stopwatch? _healthyFor;
  Timer? _probeTimer;
  Future<void>? _probeTask;
  MobileRuntimeClient? _probingClient;
  int? _probingEpoch;

  /// Set when the path changed or the app came back: the socket is then likely
  /// dead, so the second check does not wait long.
  bool _pathSuspect = false;
  Timer? _networkPathTimer;
  int _networkPathEpoch = 0;
  ConnectionAttempt? _openingAttempt;
  Completer<void>? _buildAttempt;
  Future<void>? _connectionAttempt;
  Future<void>? _retirement;
  TerminalSnapshotRetention? _snapshotRetention;
  int _lifecycleEpoch = 0;
  AppLifecycleState _lifecycleState = .resumed;
  bool _disposed = false;

  @override
  Future<MobileRuntimeClient> build(String hostId) async {
    final buildAttempt = Completer<void>();
    _buildAttempt = buildAttempt;
    _terminalReplayCache = ref.read(mobileTerminalReplayCacheProvider);
    _lifecycleState = ref.read(appLifecycleControllerProvider);
    ref.listen(appLifecycleControllerProvider, _handleLifecycleChange);
    ref.listen(networkPathChangesProvider, (_, next) {
      final change = next.asData?.value;
      if (change != null) _handleNetworkPathChange(change);
    });
    ref.listen(hostConnectionHealthControllerProvider(hostId), (_, _) {});
    // Pairing again is a way back after losing access, and must not wait.
    ref.listen(pairedHostsControllerProvider, (previous, next) {
      final before = previous?.value
          ?.where((host) => host.id == hostId)
          .firstOrNull;
      final after = next.value?.where((host) => host.id == hostId).firstOrNull;
      if (_withdrawn != null &&
          after != null &&
          after.pairedAt != before?.pairedAt) {
        unawaited(reconnectNow());
      }
    }, onError: (Object _, StackTrace _) {});
    // A host can remain connected on a dashboard with no terminal route.
    // Release retained histories on system pressure in that case too.
    final memoryObserver = _HostTerminalMemoryObserver(
      () => _client?.discardTerminalSnapshotCache(),
    );
    WidgetsBinding.instance.addObserver(memoryObserver);
    ref.onDispose(() => WidgetsBinding.instance.removeObserver(memoryObserver));
    ref.onDispose(_dispose);
    try {
      final client = await _openClient();
      await _bindClient(client);
      return client;
    } catch (error, stackTrace) {
      _scheduleRetry(error);
      Error.throwWithStackTrace(error, stackTrace);
    } finally {
      buildAttempt.complete();
      if (identical(_buildAttempt, buildAttempt)) {
        _buildAttempt = null;
      }
    }
  }

  Future<MobileRuntimeClient> requireUsableClient() async {
    await _buildAttempt?.future;
    var client = _client;
    if (client != null && client.isConnectionUsable) {
      return client;
    }
    // A dependent screen is not an explicit Retry action. Join recovery
    // without resetting its backoff.
    if (_connectionAttempt != null) {
      await _connectionAttempt;
    } else if (_retryWindow.error == null && !state.hasError) {
      await _runReconnect();
    }
    client = _client;
    if (client != null && client.isConnectionUsable) {
      return client;
    }
    final error = state.error;
    if (error != null) {
      throw error;
    }
    throw const RuntimeConnectionLost();
  }

  Future<void> reconnectNow() {
    final pending = _buildAttempt?.future ?? _connectionAttempt;
    if (pending != null) return pending;
    _retryWindow.manualRetry();
    return _runReconnect();
  }

  Future<RuntimeRestartResult> restartRuntime({bool force = false}) async {
    // state.value retains the client a reconnect already disposed, so only
    // the bound live client may carry a restart.
    final client = _client;
    if (client == null) {
      throw StateError('Host is not connected.');
    }
    try {
      final result = await client.restartRuntime(force: force);
      if (_disposed || !identical(_client, client)) return result;
      _cancelProbeTimer();
      final closeSub = _closeSub;
      _closeSub = null;
      _client = null;
      _terminalReplayCache?.invalidateSource(client, retire: true);
      _holdSnapshotRetention(client);
      _retireClient(client, closeSub);
      state = const AsyncLoading<MobileRuntimeClient>();
      unawaited(_recoverAfterRuntimeRestart());
      return result;
    } on RuntimeRestartBusyException {
      rethrow;
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'could not restart runtime host $hostId',
        error,
        stackTrace,
      );
      rethrow;
    }
  }

  /// Closes the connection while nobody sees the app, done once it is closed.
  /// Returning to the foreground opens it again.
  Future<void> releaseForBackground() async {
    if (_disposed || _lifecycleState == AppLifecycleState.resumed) return;
    _openingAttempt?.cancel();
    final client = _client;
    if (client != null) {
      _cancelProbeTimer();
      final closeSub = _closeSub;
      _closeSub = null;
      _client = null;
      _terminalReplayCache?.invalidateSource(client, retire: true);
      _holdSnapshotRetention(client);
      _retireClient(client, closeSub);
      state = const AsyncLoading<MobileRuntimeClient>();
    }
    await _retirement;
  }

  Future<void> _recoverAfterRuntimeRestart() async {
    await _retirement;
    await Future.pause(_runtimeRestartReconnectDelay);
    if (!_disposed && _client == null) {
      await reconnectNow();
    }
  }

  Future<MobileRuntimeClient> _openClient() async {
    _recovery.attempting();
    _recovery.clearLatency();
    _health(
      _refusal == null
          ? const HostConnectionHealth()
          : HostConnectionHealth(phase: 'blocked', error: _refusal),
    );
    final attempt = ConnectionAttempt();
    _openingAttempt = attempt;
    final factory = HostConnectionClientFactory(
      ref: ref,
      hostId: hostId,
      directTimeout: Duration(seconds: _retryWindow.struggling ? 8 : 3),
    );
    try {
      return await attempt.run(() async {
        // The relay would close one of the two.
        await ref.read(backgroundConnectionsProvider).yieldToPages(hostId);
        return factory.openWithin(attempt);
      });
    } finally {
      attempt.finish();
      if (identical(_openingAttempt, attempt)) _openingAttempt = null;
    }
  }

  Future<void> _bindClient(MobileRuntimeClient client) async {
    if (_disposed) {
      await client.dispose();
      return;
    }
    _cancelProbeTimer();
    final previousClient = _client;
    _client = null;
    final previousCloseSub = _closeSub;
    _closeSub = null;
    await _cancelCloseSubscription(previousCloseSub);
    if (previousClient != null && !identical(previousClient, client)) {
      _terminalReplayCache?.invalidateSource(previousClient, retire: true);
      _holdSnapshotRetention(previousClient);
      await previousClient.dispose();
    }
    client.installTerminalSnapshotRetention(_snapshotRetention);
    _snapshotRetention = null;
    if (_disposed) {
      await client.dispose();
      return;
    }
    if (!client.isConnectionUsable) {
      _snapshotRetention = client.detachTerminalSnapshotRetention();
      await client.dispose();
      throw const RuntimeConnectionLost();
    }
    _client = client;
    _refusal = null;
    _withdrawn = null;
    _pathSuspect = false;
    _recovery.connected();
    _health(
      HostConnectionHealth(
        phase: 'connected',
        transport: client.transport,
        connectedAt: DateTime.now().toUtc(),
      ),
    );
    _healthyFor = _lifecycleState == AppLifecycleState.resumed
        ? (Stopwatch()..start())
        : null;
    final closeSub = client.connectionFailures.listen(
      (failure) => _handleClientEnded(
        client,
        failure.$1,
        failure.$2 ?? StackTrace.current,
      ),
      onDone: () =>
          _handleClientEnded(client, const RuntimeConnectionLost(), .current),
      cancelOnError: false,
    );
    _closeSub = closeSub;
    _armProbeTimer(client);
  }

  void _handleClientEnded(
    MobileRuntimeClient client,
    Object error,
    StackTrace stackTrace,
  ) {
    if (_disposed || !identical(_client, client)) {
      return;
    }
    _recovery.lost();
    _client = null;
    _terminalReplayCache?.invalidateSource(client, retire: true);
    _holdSnapshotRetention(client);
    final closeSub = _closeSub;
    _healthyFor = null;
    _cancelProbeTimer();
    _closeSub = null;
    // Publish the cleanup barrier before notifying synchronous listeners.
    // A replacement relay must not authenticate while its predecessor is
    // still closing, or the edge may evict one of the two connections.
    _retireClient(client, closeSub);
    // This Host had accepted the phone, so why the connection ended says
    // nothing about the next one. A real refusal shows when it is opened.
    // Only a newer connection of this phone must not be fought over.
    // Coming back to the app or pressing Retry takes it over.
    final failure =
        isRetryableHostFailure(error) || error is RuntimeConnectionReplaced
        ? error
        : const RuntimeConnectionLost();
    _scheduleRetry(failure, immediate: true);
    state = AsyncError(failure, stackTrace);
    _logger.warning(
      'connection to host $hostId ended; scheduling recovery',
      error,
      stackTrace,
    );
  }

  void _handleLifecycleChange(
    AppLifecycleState? previous,
    AppLifecycleState next,
  ) {
    if (_lifecycleState == next) return;
    _lifecycleState = next;
    _lifecycleEpoch += 1;
    _cancelProbeTimer();
    _cancelNetworkPathRecovery();
    _healthyFor = null;
    if (next != AppLifecycleState.resumed) {
      _recovery.clearLatency();
      _health(_lastHealth);
      if (next == AppLifecycleState.paused) _openingAttempt?.cancel();
      _retryTimer?.cancel();
      _retryTimer = null;
      return;
    }
    if (previous == AppLifecycleState.resumed) {
      return;
    }
    unawaited(_resumeRecovery(_lifecycleEpoch));
  }

  Future<void> _resumeRecovery(int epoch) async {
    final pending = _buildAttempt?.future ?? _connectionAttempt;
    if (pending != null) await pending;
    if (_disposed ||
        epoch != _lifecycleEpoch ||
        _lifecycleState != AppLifecycleState.resumed) {
      return;
    }
    final client = _client;
    if (client == null) {
      _retryWindow.accelerateForResume();
      await _runReconnect();
      return;
    }
    _healthyFor = Stopwatch()..start();
    _pathSuspect = true;
    await _probe(client);
  }

  void _cancelProbeTimer() {
    _probeTimer?.cancel();
    _probeTimer = null;
  }

  void _cancelNetworkPathRecovery() {
    _networkPathEpoch += 1;
    _networkPathTimer?.cancel();
    _networkPathTimer = null;
  }

  void _handleNetworkPathChange(NetworkPathChange change) {
    _cancelNetworkPathRecovery();
    if (_disposed ||
        _lifecycleState != AppLifecycleState.resumed ||
        !change.available) {
      // A missing default route is not proof that a LAN Host is unreachable.
      // Keep the ordinary recovery policy; accelerate only when a path returns.
      return;
    }
    final epoch = _networkPathEpoch;
    _networkPathTimer = Timer(_networkPathSettleDelay, () {
      _networkPathTimer = null;
      unawaited(_recoverAfterNetworkPathChange(epoch));
    });
  }

  Future<void> _recoverAfterNetworkPathChange(int epoch) async {
    // A handover during authentication or a reconnect must not open a second
    // socket. Only the latest event may act after that attempt completes.
    final pending = _buildAttempt?.future ?? _connectionAttempt;
    if (pending != null) await pending;
    if (_disposed ||
        epoch != _networkPathEpoch ||
        _lifecycleState != AppLifecycleState.resumed) {
      return;
    }
    final client = _client;
    if (client != null && client.isConnectionUsable) {
      _pathSuspect = true;
      await _probe(client);
      return;
    }
    // A refusal keeps its slow schedule and a cloud its Retry-After. Do not reset
    // the existing retry index even when a transport retry can run sooner.
    if (state.isLoading || !_retryWindow.accelerateForPath()) {
      return;
    }
    await _runReconnect();
  }

  bool _ownsForegroundClient(MobileRuntimeClient client, int epoch) =>
      !_disposed &&
      identical(_client, client) &&
      epoch == _lifecycleEpoch &&
      _lifecycleState == AppLifecycleState.resumed;

  void _armProbeTimer(MobileRuntimeClient client) {
    final epoch = _lifecycleEpoch;
    if (!_ownsForegroundClient(client, epoch)) return;
    _cancelProbeTimer();
    final interval = _timing.probeInterval;
    // Rearm only after completion; a slow probe cannot queue up ticks.
    _probeTimer = Timer(interval, () {
      _probeTimer = null;
      if (_ownsForegroundClient(client, epoch)) {
        unawaited(_probe(client));
      }
    });
  }

  Future<void> _probe(MobileRuntimeClient client) {
    final epoch = _lifecycleEpoch;
    if (!_ownsForegroundClient(client, epoch)) return Future<void>.value();
    final pending = _probeTask;
    if (pending != null &&
        identical(_probingClient, client) &&
        _probingEpoch == epoch) {
      return pending;
    }
    _probingClient = client;
    _probingEpoch = epoch;
    late final Future<void> task;
    task = _probeAndConfirm(client, epoch).whenComplete(() {
      if (identical(_probeTask, task)) {
        _probeTask = null;
        _probingClient = null;
        _probingEpoch = null;
      }
    });
    _probeTask = task;
    return task;
  }

  Future<void> _probeAndConfirm(MobileRuntimeClient client, int epoch) async {
    _cancelProbeTimer();
    final activityBefore = client.lastActivityAt;
    var attempt = 1;
    var patience = const Duration(seconds: 4);
    try {
      var probeElapsed = Stopwatch()..start();
      try {
        await client.probeConnection();
      } on TimeoutException {
        if (!_ownsForegroundClient(client, epoch)) return;
        _recovery.clearLatency();
        _health(_lastHealth);
        _healthyFor = null;
        _logUnanswered(client, attempt, patience, activityBefore);
        // A single lost or slow status reply is not a dead connection.
        // Confirm once on the same socket before retiring its sessions.
        await Future<void>.delayed(_timing.probeConfirmationDelay);
        if (!_ownsForegroundClient(client, epoch)) return;
        probeElapsed = Stopwatch()..start();
        attempt = 2;
        if (!_pathSuspect) patience = _timing.confirmationTimeout;
        await (_pathSuspect
            ? client.probeConnection()
            : client.probeConnection(_timing.confirmationTimeout));
      }
      if (_ownsForegroundClient(client, epoch)) {
        _pathSuspect = false;
        _recovery.probeSucceeded(probeElapsed.elapsed);
        _health(_lastHealth);
        final healthy = _healthyFor ??= (Stopwatch()..start());
        if (healthy.elapsed >= _timing.stableConnectionDuration) {
          _retryWindow.healthy();
        }
      }
    } on Object catch (error, stackTrace) {
      if (!_ownsForegroundClient(client, epoch)) {
        return;
      }
      _recovery.clearLatency();
      _health(_lastHealth);
      _healthyFor = null;
      if (error is TimeoutException) {
        _logUnanswered(client, attempt, patience, activityBefore);
      }
      // Replies wait behind terminal output on a slow path. As long as
      // anything arrives the path works, and a new connection would only
      // have to send all of it again. The next check decides.
      if (error is TimeoutException &&
          client.isConnectionUsable &&
          client.lastActivityAt != activityBefore) {
        return;
      }
      // A rejected RPC is not proof of transport loss. Real socket failures
      // also flow through connectionFailures and retire the client there.
      if (!isHostReachabilityFailure(normalizeHostConnectionError(error))) {
        _logger.warning(
          'connection health RPC failed for host $hostId',
          error,
          stackTrace,
        );
        return;
      }
      _logger.warning(
        'connection health probe failed for host $hostId; reconnecting',
        error,
        stackTrace,
      );
      _handleClientEnded(
        client,
        normalizeHostConnectionError(error),
        stackTrace,
      );
    } finally {
      if (_ownsForegroundClient(client, epoch)) _armProbeTimer(client);
    }
  }

  /// What tells a slow path from a dead one, without address or identity.
  void _logUnanswered(
    MobileRuntimeClient client,
    int attempt,
    Duration patience,
    DateTime? activityBefore,
  ) {
    final received = client.lastActivityAt != activityBefore;
    final line =
        'heartbeat unanswered: attempt=$attempt '
        'waited=${patience.inSeconds}s received=$received '
        'transport=${client.transport}';
    final repeats = _heartbeatLog.admit(line);
    if (repeats != null) _logger.warning('$line repeats=$repeats');
  }

  void _scheduleRetry(Object error, {bool immediate = false}) {
    if (_disposed) return;
    _recovery.unsuccessful();
    _retryWindow.failed(error, immediate: immediate);
    _retryTimer?.cancel();
    _retryTimer = null;
    _refusal = isRetryableHostFailure(error) ? null : hostFailureCause(error);
    if (isDeviceRevocation(error) ||
        error is RelayAccessDenied ||
        error is AccountSignInRequired) {
      final cause = hostFailureCause(error);
      if (_withdrawn != cause) {
        _withdrawn = cause;
        // Signing in again brings the account back, and a direct pairing that
        // only cannot be reached may still stand.
        final keepUnsent =
            error is AccountSignInRequired ||
            error is RelayAccessDenied && error.pairedDirectly;
        // Not while a provider is still being built.
        unawaited(Future.microtask(() => _forgetHost(keepUnsent: keepUnsent)));
      }
    }
    if (error is RuntimeConnectionReplaced) {
      _health(HostConnectionHealth(phase: 'blocked', error: _refusal));
      return;
    }
    _armRetryTimer();
  }

  Future<void> _forgetHost({required bool keepUnsent}) async {
    if (_disposed) return;
    _snapshotRetention = null;
    try {
      await RevokedHostCleanup.of(ref).run(hostId, keepUnsent: keepUnsent);
    } on Object catch (error, stackTrace) {
      _logger.warning('could not clear host $hostId', error, stackTrace);
    }
  }

  void _armRetryTimer() {
    if (_disposed || _lifecycleState != AppLifecycleState.resumed) {
      return;
    }
    final error = _retryWindow.error;
    if (error == null || error is RuntimeConnectionReplaced) return;
    _retryTimer?.cancel();
    final delay = _retryWindow.remaining;
    _health(
      HostConnectionHealth(
        phase: _refusal == null ? 'retrying' : 'blocked',
        error: hostFailureCause(error),
        nextRetryAt: DateTime.now().toUtc().add(delay),
      ),
    );
    _retryTimer = Timer(delay, () {
      _retryTimer = null;
      unawaited(_runReconnect());
    });
  }

  Future<void> _runReconnect() {
    final buildAttempt = _buildAttempt;
    if (buildAttempt != null) return buildAttempt.future;
    final activeAttempt = _connectionAttempt;
    if (activeAttempt != null) {
      return activeAttempt;
    }
    if (_disposed || _lifecycleState != AppLifecycleState.resumed) {
      return Future<void>.value();
    }
    if (_retryWindow.remaining > Duration.zero) {
      _armRetryTimer();
      return Future<void>.value();
    }
    // Publish ownership before AsyncLoading synchronously notifies listeners
    // that may immediately request the same Host.
    final completion = Completer<void>();
    final attempt = completion.future;
    _connectionAttempt = attempt;
    unawaited(
      _performReconnect().then<void>(
        (_) {
          if (identical(_connectionAttempt, attempt)) _connectionAttempt = null;
          completion.complete();
        },
        onError: (Object error, StackTrace stackTrace) {
          if (identical(_connectionAttempt, attempt)) _connectionAttempt = null;
          completion.completeError(error, stackTrace);
        },
      ),
    );
    return attempt;
  }

  Future<void> _performReconnect() async {
    _cancelProbeTimer();
    _healthyFor = null;
    _retryTimer?.cancel();
    _retryTimer = null;
    _retryWindow.starting();
    final previousClient = _client;
    _client = null;
    final previousCloseSub = _closeSub;
    _closeSub = null;
    if (previousClient != null) {
      _terminalReplayCache?.invalidateSource(previousClient, retire: true);
      _holdSnapshotRetention(previousClient);
      _retireClient(previousClient, previousCloseSub);
    }
    if (!_disposed) {
      state = const AsyncLoading<MobileRuntimeClient>();
    }
    await _retirement;
    // The app may have backgrounded while closing the old transport.
    if (_disposed || _lifecycleState != AppLifecycleState.resumed) {
      return;
    }
    try {
      final client = await _openClient();
      await _bindClient(client);
      if (!_disposed &&
          identical(_client, client) &&
          client.isConnectionUsable) {
        state = AsyncData(client);
      }
    } on Object catch (error, stackTrace) {
      if (_disposed) {
        return;
      }
      _logger.warning('could not reconnect to host $hostId', error, stackTrace);
      _scheduleRetry(error);
      state = AsyncError(error, stackTrace);
    }
  }

  void _holdSnapshotRetention(MobileRuntimeClient client) {
    final retained = client.detachTerminalSnapshotRetention();
    if (retained != null) _snapshotRetention = retained;
  }

  void _retireClient(
    MobileRuntimeClient client,
    StreamSubscription<(Object, StackTrace?)>? subscription,
  ) {
    final previous = _retirement;
    late final Future<void> retirement;
    // Leave synchronous connectionFailures delivery before cancelling it.
    retirement =
        Future<void>.microtask(() async {
          await previous;
          await _cancelCloseSubscription(subscription);
          try {
            await client.dispose();
          } on Object catch (error, stackTrace) {
            _logger.warning(
              'could not retire runtime connection for $hostId',
              error,
              stackTrace,
            );
          }
        }).whenComplete(() {
          if (identical(_retirement, retirement)) _retirement = null;
        });
    _retirement = retirement;
  }

  Future<void> _cancelCloseSubscription(
    StreamSubscription<(Object, StackTrace?)>? subscription,
  ) async {
    if (subscription == null) {
      return;
    }
    try {
      await subscription.cancel().timeout(_connectionCleanupTimeout);
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'runtime event subscription did not cancel cleanly for $hostId',
        error,
        stackTrace,
      );
    }
  }

  void _dispose() {
    _disposed = true;
    _openingAttempt?.cancel();
    _healthyFor = null;
    _cancelProbeTimer();
    _cancelNetworkPathRecovery();
    _retryTimer?.cancel();
    _retryTimer = null;
    final closeSub = _closeSub;
    _closeSub = null;
    final client = _client;
    _client = null;
    if (client != null) {
      _terminalReplayCache?.invalidateSource(client, retire: true);
      _retireClient(client, closeSub);
    } else {
      unawaited(_cancelCloseSubscription(closeSub));
    }
  }

  void _health(HostConnectionHealth value) {
    _lastHealth = value;
    final observed = value.withDiagnostics(_recovery.snapshot);
    scheduleMicrotask(() {
      if (!_disposed && ref.mounted) {
        ref
            .read(hostConnectionHealthControllerProvider(hostId).notifier)
            .update(observed);
      }
    });
  }
}

class _HostTerminalMemoryObserver with WidgetsBindingObserver {
  _HostTerminalMemoryObserver(this.onPressure);

  final VoidCallback onPressure;

  @override
  void didHaveMemoryPressure() => onPressure();
}
