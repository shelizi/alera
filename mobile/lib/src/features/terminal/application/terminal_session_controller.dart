import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_retry_policy.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_tab_session.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_compose_delivery.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_input_batcher.dart';
import 'package:flutter/widgets.dart';
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'terminal_session_controller.g.dart';
part 'terminal_session_input.dart';

const Duration _foregroundProbeTimeout = Duration(seconds: 8);

// Connection recovery is owned by the shared Host controller. A failed
// initial attach may recover when the terminal client becomes available;
// a separate Riverpod retry would dispose this view's lease and listeners.
Duration? _disableTerminalSessionRetry(int count, Object error) => null;

// Legacy Hosts detach at the connection/session level. Even named leases
// share the connection's output watermark. A returning tab must not attach
// until the previous incarnation has finished its attach and cleanup.
// Weak client keys and empty-lane removal avoid retaining idle connections.
final _attachmentLanes = Expando<Map<String, Future<void>>>();

Future<T> _inAttachmentLane<T>(
  MobileTerminalClient client,
  String tabId,
  Future<T> Function() operation,
) async {
  final lanes = _attachmentLanes[client] ??= {};
  final previous = lanes[tabId];
  final released = Completer<void>();
  lanes[tabId] = released.future;
  try {
    if (previous != null) await previous;
    return await operation();
  } finally {
    if (identical(lanes[tabId], released.future)) lanes.remove(tabId);
    released.complete();
  }
}

String _newMobileTerminalViewLeaseId() {
  final random = Random.secure();
  return base64UrlEncode(List<int>.generate(24, (_) => random.nextInt(256)))
      .replaceAll('=', '');
}

@Riverpod(retry: _disableTerminalSessionRetry)
class TerminalSessionController extends _$TerminalSessionController {
  final Logger _logger = Logger('TerminalSessionController');
  late final TerminalInputBatcher _inputBatcher = TerminalInputBatcher((
    bytes,
    revision,
  ) {
    if (revision != inputAttachmentRevision) {
      return Future<void>.error(
        StateError('Terminal input attachment changed.'),
      );
    }
    return _runAttachedOperation(
      (client, sessionId) => client.writeTerminal(sessionId, bytes),
      input: true,
    );
  });
  MobileTerminalClient? _client;
  String? _sessionId;
  StreamSubscription<MobileRuntimeEvent>? _driverSub;
  MobileTerminalAttachmentOutput? _boundOutputHandoff;
  bool _cleanupRegistered = false;
  bool _disposed = false;
  bool _recovering = false;
  bool _initialAttaching = true;
  bool _desktopReclaimed = false;
  bool _viewActive = true;
  int _viewActivityEpoch = 0;
  int _lifecycleEpoch = 0;
  // A phone tab owns its own Host view, not one shared socket. Retain across
  // transport reconnect; a stale alternate client must not claim its token.
  final String _viewLeaseId = _newMobileTerminalViewLeaseId();
  // One logical View UUID spans socket reconnects; a physical attachment
  // revision does not. A stale close click cannot borrow a later attachment.
  int _attachmentRevision = 0;
  Completer<void>? _recoveryCompletion;
  Future<void>? _explicitReconnect;
  MobileTerminalClient? _pendingRecoveryClient;
  // Null until the terminal has been laid out. Claiming a viewport resizes the
  // live PTY, so a guess here is a resize to a size nobody is looking at.
  int? _cols;
  int? _rows;

  bool get supportsRestart => _client?.supportsTerminalRestart ?? false;

  /// Hidden warm views consume output but cannot send user input or start a
  /// first attachment. A view that already has a session rebinds when the
  /// host replaces the socket, including while it is hidden.
  void setViewActive(bool active) {
    if (_disposed || _viewActive == active) return;
    _viewActive = active;
    _viewActivityEpoch++;
    if (!active) return;
    // A hidden view rebinds itself when the socket is replaced. Becoming
    // visible still recovers if that rebind has not published yet.
    scheduleMicrotask(() {
      if (_disposed ||
          !_viewActive ||
          _desktopReclaimed ||
          _initialAttaching ||
          _recovering) {
        return;
      }
      final current = ref.read(terminalClientProvider(hostId));
      if (current is AsyncData<MobileTerminalClient> &&
          (!identical(current.value, _client) || state is AsyncLoading)) {
        unawaited(_recoverWithClient(current.value));
      }
    });
  }

  /// Local proof for a one-shot shortcut chosen while a sheet is open.
  int? get inputAttachmentRevision {
    if (_disposed ||
        !_viewActive ||
        _recovering ||
        _initialAttaching ||
        _desktopReclaimed) {
      return null;
    }
    final session = state.value;
    if (state is! AsyncData<TerminalTabSession> ||
        session == null ||
        !session.running ||
        session.sessionId != _sessionId) {
      return null;
    }
    final current = ref.read(terminalClientProvider(hostId));
    final bound = _client;
    if (current is! AsyncData<MobileTerminalClient> ||
        !identical(current.value, bound) ||
        (bound is MobileRuntimeClient && !bound.isConnectionUsable)) {
      return null;
    }
    return _attachmentRevision + _viewActivityEpoch;
  }

  /// Only an already bound, ready UI attachment may authorize moved Tab
  /// deletion. This never triggers provider creation or a new Host attach.
  String? get attachedViewLeaseId {
    if (_disposed ||
        _recovering ||
        _desktopReclaimed ||
        _client is! MobileScopedTerminalViewLeaseClient ||
        !(_client! as MobileScopedTerminalViewLeaseClient)
            .supportsNamedTerminalViewLease) {
      return null;
    }
    // The old ready Terminal state can briefly survive a Host socket change
    // before the recovery listener has bound the replacement Client. It must
    // not grant a Close to the new Host using an attachment from the old one.
    // This only checks the current in-app connection, not durable cross-app
    // or cross-device physical View ownership.
    final currentClient = ref.read(terminalClientProvider(hostId));
    if (currentClient is! AsyncData<MobileTerminalClient> ||
        !identical(currentClient.value, _client)) {
      return null;
    }
    return switch (state) {
      AsyncData(value: final session) when session.sessionId == _sessionId =>
        _viewLeaseId,
      _ => null,
    };
  }

  /// Synchronous proof of the same ready UI attachment at click time.
  ({String viewLeaseId, int revision})? get observedAttachedView {
    final lease = attachedViewLeaseId;
    return lease == null
        ? null
        : (viewLeaseId: lease, revision: _attachmentRevision);
  }

  Future<MobileTerminalSession> _attachWithOriginalView(
    MobileTerminalClient client,
  ) {
    final scoped = client is MobileScopedTerminalViewLeaseClient
        ? client as MobileScopedTerminalViewLeaseClient
        : null;
    if (scoped != null && scoped.supportsNamedTerminalViewLease) {
      return scoped.attachTerminalWithViewLease(
        tabId,
        viewLeaseId: _viewLeaseId,
        cols: _cols,
        rows: _rows,
      );
    }
    // Older runtimes continue to attach only never-transferred tabs; a moved
    // Host deliberately rejects an unnamed view.
    return client.attachTerminal(tabId, cols: _cols, rows: _rows);
  }

  @override
  Future<TerminalTabSession> build(String hostId, String tabId) async {
    _registerCleanup();
    // Keep the auto-disposed connection provider alive without rebuilding this
    // controller on every reconnect. Recovery owns the loading phase so the UI
    // can distinguish reconnecting from a first start.
    ref.listen(terminalClientProvider(hostId), (_, next) {
      if (_initialAttaching) return;
      switch (next) {
        case AsyncLoading()
            when !_disposed && _client != null && !_desktopReclaimed:
          // A visible session stays on screen while the host reconnects.
          // Replacing it with the loading surface unmounts the emulator and
          // reads as the terminal restarting after a background switch.
          if (state.hasValue && _sessionId != null) break;
          state = const AsyncLoading<TerminalTabSession>(progress: 0.25);
        case AsyncError(:final error, :final stackTrace)
            when !_disposed && !_recovering && !_desktopReclaimed:
          _noteConnectionLoss(error, stackTrace);
        case AsyncData(value: final client)
            when !_disposed &&
                !identical(_client, client) &&
                !_desktopReclaimed:
          unawaited(_recoverWithClient(client));
        default:
          break;
      }
    });
    ref.listen(appLifecycleControllerProvider, _handleLifecycleChange);
    try {
      var client = await ref.read(terminalClientProvider(hostId).future);
      while (true) {
        if (_disposed) {
          throw StateError('Terminal controller disposed before attach.');
        }
        if (_desktopReclaimed) throw const DesktopReclaimedTerminal();
        // An initial reply can arrive after the provider switched sockets.
        // Record its actual lease so verified handoff can release it, but
        // never publish that obsolete connection to the visible Terminal.
        final bound = await _attachAndBind(client);
        if (_disposed) return bound;
        final latest = ref.read(terminalClientProvider(hostId));
        if (latest is AsyncData<MobileTerminalClient> &&
            identical(latest.value, client)) {
          return bound;
        }
        _boundOutputHandoff?.discard();
        _boundOutputHandoff = null;
        client = await ref.read(terminalClientProvider(hostId).future);
      }
    } finally {
      _initialAttaching = false;
    }
  }

  void _handleLifecycleChange(
    AppLifecycleState? previous,
    AppLifecycleState next,
  ) {
    _lifecycleEpoch += 1;
    if (_disposed ||
        !_viewActive ||
        next != AppLifecycleState.resumed ||
        previous == AppLifecycleState.resumed ||
        _desktopReclaimed) {
      return;
    }
    final client = _client;
    // All production terminal tabs share MobileRuntimeClient. Its Host
    // controller already performs a single, confirmed foreground probe.
    // Reattaching a tab after the first timeout races that confirmation.
    // Independent terminal-client implementations retain their own probe.
    if (client != null && client is! MobileRuntimeClient) {
      unawaited(_recoverIfConnectionLost(client));
    }
  }

  /// Returning to the foreground does not, by itself, mean the session is
  /// gone. Re-attaching regardless takes the tab through its loading state,
  /// which disposes the compose bar along with whatever it was waiting on: a
  /// path picked from the gallery landed on a dead controller and vanished,
  /// and the terminal appeared to restart every time the picker closed. One
  /// round trip separates the two cases, and a connection that answers is
  /// still delivering output, so nothing needs re-attaching.
  Future<void> _recoverIfConnectionLost(MobileTerminalClient client) async {
    if (_recovering || _explicitReconnect != null || _initialAttaching) return;
    final epoch = _lifecycleEpoch;
    final revision = _attachmentRevision;
    try {
      await client.probeConnection().timeout(_foregroundProbeTimeout);
      return;
    } on Object catch (error, stackTrace) {
      if (_disposed ||
          !_viewActive ||
          !identical(_client, client) ||
          epoch != _lifecycleEpoch ||
          revision != _attachmentRevision ||
          _recovering ||
          _explicitReconnect != null ||
          ref.read(appLifecycleControllerProvider) !=
              AppLifecycleState.resumed) {
        return;
      }
      _logger.warning(
        'foreground probe failed for terminal $tabId; reattaching',
        error,
        stackTrace,
      );
    }
    if (_disposed ||
        !_viewActive ||
        _desktopReclaimed ||
        !identical(_client, client)) {
      return;
    }
    await _recoverWithClient(client, showStartingState: true);
  }

  void _registerCleanup() {
    if (_cleanupRegistered) {
      return;
    }
    _cleanupRegistered = true;
    ref.onDispose(() {
      _disposed = true;
      _inputBatcher.dispose();
      _boundOutputHandoff?.discard();
      _boundOutputHandoff = null;
      unawaited(_driverSub?.cancel());
      final client = _client;
      final sessionId = _sessionId;
      if (client != null && sessionId != null) {
        unawaited(_detachInOrder(client, sessionId));
      }
    });
  }

  Future<TerminalTabSession> _attachAndBind(MobileTerminalClient client) =>
      _inAttachmentLane(client, tabId, () async {
        // A controller that disappeared while queued must not send an RPC.
        if (_disposed) {
          throw StateError('Terminal controller disposed before attach.');
        }
        if (_desktopReclaimed) throw const DesktopReclaimedTerminal();
        final session = await _attachAfterVerifiedHandoff(client);
        return _bindSession(client, session);
      });

  Future<void> _detachInOrder(MobileTerminalClient client, String sessionId) =>
      _inAttachmentLane(client, tabId, () => _detachQuietly(client, sessionId));

  // Bind (or retire a late response) before releasing the attachment lane.
  Future<TerminalTabSession> _bindSession(
    MobileTerminalClient client,
    MobileTerminalSession session,
  ) async {
    final sessionId = session.attachment.sessionId;
    if (_disposed) {
      session.outputHandoff?.discard();
      _logger.warning(
        'discarding terminal session $sessionId after controller disposal',
      );
      // Disposal already queued cleanup for the last bound session. Do not
      // send a second detach if this late reattach returned the same one.
      if (!identical(_client, client) || _sessionId != sessionId) {
        await _detachQuietly(client, sessionId);
      }
      return TerminalTabSession(
        sessionId: sessionId,
        snapshot: session.attachment.snapshot,
        replaySource: client,
        created: session.attachment.created,
        running: session.attachment.running,
        snapshotCols: session.attachment.snapshotCols,
        snapshotRows: session.attachment.snapshotRows,
        lineHistory: session.attachment.lineHistory,
        portableHistory: session.attachment.portableHistory,
        output: client.terminalOutput.where(
          (event) => event.sessionId == sessionId,
        ),
      );
    }
    final previousClient = _client;
    final previousSessionId = _sessionId;
    if (!identical(_boundOutputHandoff, session.outputHandoff)) {
      _boundOutputHandoff?.discard();
      _boundOutputHandoff = session.outputHandoff;
    }
    unawaited(_driverSub?.cancel());
    if (previousClient != null &&
        previousSessionId != null &&
        (!identical(previousClient, client) ||
            previousSessionId != sessionId)) {
      unawaited(_detachInOrder(previousClient, previousSessionId));
    }
    _client = client;
    _sessionId = sessionId;
    final revision = ++_attachmentRevision;
    _driverSub = client.events.listen(
      (event) {
        if (_disposed ||
            !identical(_client, client) ||
            _attachmentRevision != revision ||
            event.name != 'terminalDriverChanged' ||
            event.payload['sessionId'] != sessionId) {
          return;
        }
        final driver = asJsonMap(event.payload['driver']);
        if (driver['kind'] == 'desktop') {
          _desktopReclaimed = true;
          _boundOutputHandoff?.discard();
          _boundOutputHandoff = null;
          state = AsyncError(const DesktopReclaimedTerminal(), .current);
        }
      },
      onError: (Object error, StackTrace stackTrace) {
        if (_disposed) {
          _logger.warning(
            'terminal client reported an error after controller disposal',
            error,
            stackTrace,
          );
          return;
        }
        if (!_initialAttaching &&
            !_recovering &&
            !_desktopReclaimed &&
            identical(_client, client) &&
            _attachmentRevision == revision) {
          _noteConnectionLoss(error, stackTrace);
        }
      },
      onDone: () {
        if (_disposed) {
          _logger.warning('terminal client ended after controller disposal');
          return;
        }
        if (!_initialAttaching &&
            !_recovering &&
            !_desktopReclaimed &&
            identical(_client, client) &&
            _attachmentRevision == revision) {
          _noteConnectionLoss(
            const RuntimeConnectionLost(),
            StackTrace.current,
          );
        }
      },
    );
    return TerminalTabSession(
      sessionId: sessionId,
      snapshot: session.attachment.snapshot,
      replaySource: client,
      created: session.attachment.created,
      running: session.attachment.running,
      snapshotCols: session.attachment.snapshotCols,
      snapshotRows: session.attachment.snapshotRows,
      lineHistory: session.attachment.lineHistory,
      portableHistory: session.attachment.portableHistory,
      output:
          session.outputHandoff?.stream ??
          client.terminalOutput.where((event) => event.sessionId == sessionId),
    );
  }

  /// A per-view Host lease is attached to exactly one *socket* client. A new
  /// socket cannot attach using the old UUID while the old socket is alive.
  /// Release only this UI's original named view and await Host acknowledgement
  /// before retrying the new attach; do not steal a UUID across connections.
  ///
  /// If the old socket cannot prove detach (including a lost reply), fail
  /// closed and leave the old Host attachment to disconnect naturally. A
  /// crash without a verified detach is not permission to reclaim its view.
  Future<void> _releaseNamedViewBeforeClientSwitch(
    MobileTerminalClient nextClient,
  ) async {
    final previousClient = _client;
    final previousSessionId = _sessionId;
    final previousScoped = previousClient is MobileScopedTerminalViewLeaseClient
        ? previousClient as MobileScopedTerminalViewLeaseClient
        : null;
    final nextScoped = nextClient is MobileScopedTerminalViewLeaseClient
        ? nextClient as MobileScopedTerminalViewLeaseClient
        : null;
    if (previousClient == null ||
        previousSessionId == null ||
        identical(previousClient, nextClient) ||
        previousScoped == null ||
        !previousScoped.supportsNamedTerminalViewLease ||
        nextScoped == null ||
        !nextScoped.supportsNamedTerminalViewLease) {
      return;
    }
    // This is deliberately strict, unlike cleanup's best-effort detach.
    await previousScoped.detachTerminalWithViewLease(
      previousSessionId,
      viewLeaseId: _viewLeaseId,
    );
    if (!identical(_client, previousClient) ||
        _sessionId != previousSessionId) {
      throw StateError(
        'Terminal view changed while its prior Host lease was released.',
      );
    }
    await _driverSub?.cancel();
    _driverSub = null;
    _client = null;
    _sessionId = null;
  }

  /// Try the new socket first: if the old socket already disconnected, its
  /// Host attachment has been released and normal reconnect must not regress
  /// by asking a dead client to detach. Only an explicit Host view-owner
  /// collision permits the guarded old-view release and *one* retry.
  Future<MobileTerminalSession> _attachAfterVerifiedHandoff(
    MobileTerminalClient nextClient,
  ) async {
    try {
      return await _attachWithOriginalView(nextClient);
    } on Object catch (error) {
      final previousClient = _client;
      final message = error.toString();
      final previousScoped =
          previousClient is MobileScopedTerminalViewLeaseClient
          ? previousClient as MobileScopedTerminalViewLeaseClient
          : null;
      final nextScoped = nextClient is MobileScopedTerminalViewLeaseClient
          ? nextClient as MobileScopedTerminalViewLeaseClient
          : null;
      if (previousClient == null ||
          identical(previousClient, nextClient) ||
          previousScoped == null ||
          !previousScoped.supportsNamedTerminalViewLease ||
          nextScoped == null ||
          !nextScoped.supportsNamedTerminalViewLease ||
          !message.contains(
            'Terminal view lease is already registered on another Host client',
          )) {
        rethrow;
      }
      await _releaseNamedViewBeforeClientSwitch(nextClient);
      if (_disposed) {
        throw StateError('Terminal controller disposed during view handoff.');
      }
      return _attachWithOriginalView(nextClient);
    }
  }

  void _noteConnectionLoss(Object error, StackTrace stackTrace) {
    if (_disposed || _desktopReclaimed || _initialAttaching || _recovering) {
      return;
    }
    // The shared host controller replaces a lost socket on its own. While
    // that replacement is in flight, the last frame stays up so the next
    // attach can append the missed bytes. A client that dies with no
    // replacement still offers Reconnect and Restart.
    if (state.hasValue &&
        _sessionId != null &&
        isRetryableHostFailure(error) &&
        _hostIsReplacingConnection()) {
      return;
    }
    state = AsyncError(error, stackTrace);
  }

  bool _hostIsReplacingConnection() {
    return switch (ref.read(terminalClientProvider(hostId))) {
      AsyncLoading() => true,
      AsyncError(:final error) when isRetryableHostFailure(error) => true,
      _ => false,
    };
  }

  Future<void> _recoverWithClient(
    MobileTerminalClient client, {
    bool showStartingState = false,
  }) async {
    // Keep a mounted session on screen while it rebinds. Dropping the hidden
    // view here is what makes the next visit show Starting terminal.
    final keepMounted = _client != null && _sessionId != null;
    if (!_viewActive && !keepMounted) return;
    if (_disposed) {
      _logger.warning('ignoring terminal recovery after controller disposal');
      return;
    }
    if (_recovering) {
      _pendingRecoveryClient = client;
      return _recoveryCompletion?.future ?? Future<void>.value();
    }
    _recovering = true;
    final completion = Completer<void>();
    _recoveryCompletion = completion;
    var nextClient = client;
    var unanswered = 0;
    try {
      while (!_desktopReclaimed && !_disposed && (_viewActive || keepMounted)) {
        _pendingRecoveryClient = null;
        final keepScreen =
            !showStartingState && state.hasValue && _sessionId != null;
        if (!keepScreen) {
          state = showStartingState
              ? const AsyncLoading<TerminalTabSession>()
              : const AsyncLoading<TerminalTabSession>(progress: 0.25);
        }
        showStartingState = false;
        try {
          final bound = await _attachAndBind(nextClient);
          if (_disposed) break;
          if (_desktopReclaimed) break;
          final pending = _pendingRecoveryClient;
          final current = ref.read(terminalClientProvider(hostId));
          if ((pending == null || identical(pending, nextClient)) &&
              current is AsyncData<MobileTerminalClient> &&
              identical(current.value, nextClient)) {
            state = AsyncData(bound);
          } else {
            // Keep the actual lease for verified handoff, not the output
            // buffer or a transient ready state from an obsolete socket.
            _boundOutputHandoff?.discard();
            _boundOutputHandoff = null;
          }
        } catch (error, stackTrace) {
          if (_disposed) {
            _logger.warning(
              'terminal recovery failed after controller disposal',
              error,
              stackTrace,
            );
            break;
          }
          // The replacement can be lost as well before it answered. The last
          // frame then waits for the next one, like for the first loss.
          final lost = isRetryableHostFailure(error);
          final replacing =
              _hostIsReplacingConnection() ||
              (nextClient is MobileRuntimeClient &&
                  !nextClient.isConnectionUsable);
          if (!(lost && keepScreen && replacing)) {
            // Nobody else repeats an attach whose reply was lost on a
            // connection that stays.
            if (lost &&
                !replacing &&
                _pendingRecoveryClient == null &&
                ++unanswered < 3) {
              continue;
            }
            state = AsyncError(error, stackTrace);
          }
        }
        final pendingClient = _pendingRecoveryClient;
        if (pendingClient == null || identical(pendingClient, nextClient)) {
          break;
        }
        nextClient = pendingClient;
      }
    } finally {
      _pendingRecoveryClient = null;
      _recovering = false;
      _recoveryCompletion = null;
      completion.complete();
    }
  }

  Future<void> reconnect() {
    if (!_viewActive) return Future<void>.value();
    final pending = _explicitReconnect;
    if (pending != null) return pending;
    final run = _reconnectOnce();
    _explicitReconnect = run;
    return run.whenComplete(() {
      if (identical(_explicitReconnect, run)) _explicitReconnect = null;
    });
  }

  Future<void> _reconnectOnce() async {
    if (_disposed) {
      _logger.warning('ignoring terminal reconnect after controller disposal');
      return;
    }
    state = const AsyncLoading<TerminalTabSession>(progress: 0.25);
    final previousClient = _client;
    try {
      final terminalProvider = terminalClientProvider(hostId);
      final current = ref.read(terminalProvider).value ?? previousClient;
      final MobileTerminalClient client;
      if (current == null || current is MobileRuntimeClient) {
        // Never invalidate the Host: doing so discards Retry-After and can
        // race other tabs' reconnects. A healthy Host only needs this view
        // reattached; an unavailable one uses its shared recovery lane.
        final host = ref.read(
          hostConnectionControllerProvider(hostId).notifier,
        );
        if (current is! MobileRuntimeClient || !current.isConnectionUsable) {
          await host.reconnectNow();
        }
        final live = await host.requireUsableClient();
        client = await ref.read(terminalProvider.future);
        if (!identical(client, live)) throw const RuntimeConnectionLost();
      } else {
        // Standalone terminal clients have no shared authenticated Host.
        ref.invalidate(terminalProvider);
        client = await ref.read(terminalProvider.future);
      }
      if (_disposed) {
        _logger.warning(
          'discarding terminal reconnect client after controller disposal',
        );
        return;
      }
      final activeRecovery = _recoveryCompletion;
      if (activeRecovery != null) {
        await activeRecovery.future;
      } else if (identical(previousClient, client) ||
          !identical(_client, client)) {
        await _recoverWithClient(client);
      }
    } catch (error, stackTrace) {
      if (_disposed) {
        _logger.warning(
          'terminal reconnect failed after controller disposal',
          error,
          stackTrace,
        );
        return;
      }
      state = AsyncError(error, stackTrace);
    }
  }

  Future<void> restartTerminal() async {
    if (_disposed) {
      _logger.warning('ignoring terminal restart after controller disposal');
      return;
    }
    final MobileTerminalClient client;
    if (_client case final currentClient?) {
      client = currentClient;
    } else {
      client = await ref.read(terminalClientProvider(hostId).future);
      if (_disposed) {
        _logger.warning(
          'discarding terminal restart client after controller disposal',
        );
        return;
      }
    }
    if (!client.supportsTerminalRestart) {
      state = AsyncError(
        UnsupportedError('The host does not support terminal restart.'),
        .current,
      );
      return;
    }
    state = const AsyncLoading<TerminalTabSession>(progress: 0.75);
    try {
      // A restart mints a new PTY, so unlike attach it always needs a size;
      // an unmeasured terminal has nothing better than the default to give.
      final bound = await _inAttachmentLane(client, tabId, () async {
        if (_disposed) {
          throw StateError('Terminal controller disposed before restart.');
        }
        if (_desktopReclaimed) throw const DesktopReclaimedTerminal();
        final current = ref.read(terminalClientProvider(hostId));
        if (current is! AsyncData<MobileTerminalClient> ||
            !identical(current.value, client)) {
          throw StateError('Host connection changed before terminal restart.');
        }
        final scoped = client is MobileScopedTerminalViewLeaseClient
            ? client as MobileScopedTerminalViewLeaseClient
            : null;
        final session = scoped != null && scoped.supportsNamedTerminalViewLease
            ? await scoped.restartTerminalWithViewLease(
                tabId,
                sessionId: _sessionId,
                viewLeaseId: _viewLeaseId,
                cols: _cols ?? defaultTerminalCols,
                rows: _rows ?? defaultTerminalRows,
              )
            : await client.restartTerminal(
                tabId,
                sessionId: _sessionId,
                cols: _cols ?? defaultTerminalCols,
                rows: _rows ?? defaultTerminalRows,
              );
        return _bindSession(client, session);
      });
      if (!_disposed && !_desktopReclaimed) state = AsyncData(bound);
    } catch (error, stackTrace) {
      if (_disposed) {
        _logger.warning(
          'terminal restart failed after controller disposal',
          error,
          stackTrace,
        );
        return;
      }
      state = AsyncError(error, stackTrace);
    }
  }

  Future<void> _runAttachedOperation(
    Future<void> Function(MobileTerminalClient client, String sessionId)
    operation, {
    bool input = false,
  }) async {
    if (!_viewActive) {
      if (input) throw StateError('Terminal view is not active.');
      return;
    }
    final activityEpoch = _viewActivityEpoch;
    final observedClient = _client;
    final observedRevision = input ? inputAttachmentRevision : null;
    if (input && observedRevision == null) {
      throw StateError('Terminal input attachment is not ready.');
    }
    // inputAttachmentRevision already proves a ready AsyncData session.
    // Dispatch raw batches synchronously before a following compose/shortcut
    // without waiting for the ACK. Awaiting future here lets compose overtake
    // the flushed keys. Non-input operations may still wait for attachment.
    final session = input ? state.value! : await future;
    if (_disposed) {
      return;
    }
    if (!_viewActive || activityEpoch != _viewActivityEpoch) {
      if (input) throw StateError('Terminal view changed.');
      return;
    }
    final client = _client;
    if (client == null) {
      throw StateError('Terminal session has no bound client.');
    }
    if (input &&
        (!identical(observedClient, client) ||
            observedRevision != inputAttachmentRevision)) {
      throw StateError('Terminal input attachment changed.');
    }
    final revision = _attachmentRevision;
    try {
      await operation(client, session.sessionId);
      return;
    } on Object catch (error) {
      if (!_isSessionNotAttached(error)) {
        rethrow;
      }
      if (_disposed || _desktopReclaimed) return;
      if (!_viewActive || activityEpoch != _viewActivityEpoch) {
        if (input) throw StateError('Terminal view changed.');
        return;
      }
      final current = ref.read(terminalClientProvider(hostId));
      if (current is! AsyncData<MobileTerminalClient> ||
          !identical(current.value, client) ||
          (client is MobileRuntimeClient && !client.isConnectionUsable)) {
        if (input) throw StateError('Terminal input attachment changed.');
        // The requested viewport is retained in _cols/_rows and the new
        // attachment will use it. Never issue another RPC on a stale socket.
        return;
      }
      final activeRecovery = _recoveryCompletion;
      if (activeRecovery != null) {
        await activeRecovery.future;
      } else if (revision == _attachmentRevision) {
        await _recoverWithClient(client);
      }
      // Concurrent operations can fail against the previous attachment even
      // after a recovery succeeded. Reuse that recovery instead of attaching
      // again and resetting the output handoff for the visible view.
      if (_disposed || _desktopReclaimed) {
        return;
      }
      if (!_viewActive || activityEpoch != _viewActivityEpoch) {
        if (input) throw StateError('Terminal view changed.');
        return;
      }
      if (state case AsyncError(:final error, :final stackTrace)) {
        _logger.warning(
          'terminal late attach recovery failed',
          error,
          stackTrace,
        );
        return;
      }
      final recovered = switch (state) {
        AsyncData(value: final value) => value,
        _ => null,
      };
      final recoveredClient = _client;
      if (recovered == null || recoveredClient == null) {
        return;
      }
      // A Host's explicit not-attached rejection permits a same-PTY retry,
      // never replay an input onto a replacement connection or new PTY.
      if (input &&
          (!identical(recoveredClient, client) ||
              recovered.sessionId != session.sessionId ||
              recovered.created ||
              inputAttachmentRevision == null)) {
        throw StateError('Terminal input attachment changed.');
      }
      try {
        await operation(recoveredClient, recovered.sessionId);
      } on Object catch (retryError, retryStackTrace) {
        if (!_isSessionNotAttached(retryError)) {
          rethrow;
        }
        if (_disposed) {
          _logger.warning('terminal retry failed after controller disposal');
          return;
        }
        _logger.warning(
          'terminal session remained unavailable after reattach',
          retryError,
          retryStackTrace,
        );
        state = AsyncError(retryError, retryStackTrace);
      }
    }
  }

  bool _isSessionNotAttached(Object error) =>
      (error is StateError ? error.message : error.toString()).contains(
        'Terminal session is not attached',
      );

  Future<void> _detachQuietly(
    MobileTerminalClient client,
    String sessionId,
  ) async {
    try {
      final scoped = client is MobileScopedTerminalViewLeaseClient
          ? client as MobileScopedTerminalViewLeaseClient
          : null;
      if (scoped != null && scoped.supportsNamedTerminalViewLease) {
        await scoped.detachTerminalWithViewLease(
          sessionId,
          viewLeaseId: _viewLeaseId,
        );
      } else {
        await client.detachTerminal(sessionId);
      }
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'could not detach terminal session $sessionId',
        error,
        stackTrace,
      );
    }
  }
}
