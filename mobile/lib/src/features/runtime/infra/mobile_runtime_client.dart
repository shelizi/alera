import 'dart:async';
import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';

import 'package:crypto/crypto.dart' as upload_crypto;
import 'package:alera_management/alera_management.dart'
    show ManagementCodedFailure, managementHostSentence;
import 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_upload.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_zip.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_entry_details.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_desktop_navigation.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_language_navigation.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_committed_ai_review.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_partial_stage.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_read_only_branches.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_hosted_review.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_scope.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_integration.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_stash.dart';

import 'package:alera_mobile/src/features/runtime/domain/terminal_snapshot_bytes.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_raw_terminal_history_page.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_line_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_portable_checkpoint.dart';
import 'package:flutter/foundation.dart' show kIsWeb;

import 'package:alera_mobile/src/features/runtime/domain/connection_attempt.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_retry_policy.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';

import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/core/mobile_protocol.dart';
import 'package:alera_mobile/src/core/mobile_git_history_trace.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_device_credentials.dart';
import 'package:alera_mobile/src/features/diagnostics/infra/crash_reporting.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_binary_output_payload.dart';
import 'package:alera_mobile/src/features/runtime/infra/relay_crypto.dart';
import 'package:alera_mobile/src/features/runtime/infra/relay_web_socket_io.dart'
    if (dart.library.js_interop) 'package:alera_mobile/src/features/runtime/infra/relay_web_socket_browser.dart';
import 'package:alera_mobile/src/features/runtime/infra/relay_wire.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/hosts/domain/pairing_offer.dart';
import 'package:alera_mobile/src/features/hosts/domain/pairing_endpoint_rules.dart';
import 'package:alera_mobile/src/features/runtime/infra/lan_certificate_trust.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_runtime_status.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_checkout.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_integration.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_archive.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_file_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_blame.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_file_compare.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_restart_result.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/settings/domain/portable_host_settings.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_forecast.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/ai_dictation/domain/speech_capabilities.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_workspace_sidebar_client.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_workspace_client.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_project_client.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_git_list_delta.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_git_history_delta.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_git_diff_snapshot.dart';
import 'package:alera_shared/log_redaction.dart';
import 'package:logging/logging.dart';
import 'package:web_socket_channel/web_socket_channel.dart';
import 'package:web_socket_channel/io.dart';

export 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_git_file_history.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_git_blame.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_git_file_compare.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_upload.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_zip.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_entry_details.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_desktop_navigation.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_language_navigation.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_committed_ai_review.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_git_partial_stage.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_hosted_review.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_scope.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_history.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_integration.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_stash.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_raw_terminal_history_page.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_line_history.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_portable_checkpoint.dart';

part 'mobile_runtime_agent_activity.dart';
part 'mobile_runtime_client_host_tools.dart';
part 'mobile_runtime_client_lifecycle.dart';
part 'mobile_runtime_client_relay.dart';
part 'mobile_runtime_transport_connection.dart';
part 'mobile_runtime_relay_authorization.dart';
part 'mobile_runtime_dictation_requests.dart';
part 'mobile_runtime_terminal_requests.dart';
part 'mobile_terminal_attachment_output.dart';
part 'mobile_terminal_output_resync.dart';
part 'mobile_runtime_codex_workspace_requests.dart';
part 'mobile_runtime_workspace_upload.dart';
part 'mobile_runtime_workspace_zip.dart';
part 'mobile_runtime_workspace_entry_details.dart';
part 'mobile_runtime_desktop_navigation.dart';
part 'mobile_runtime_language_navigation.dart';
part 'mobile_runtime_committed_ai_review.dart';
part 'mobile_runtime_git_partial_stage.dart';
part 'mobile_runtime_hosted_review.dart';
part 'mobile_runtime_nested_git.dart';

final class const MobileRuntimeConflictException({
  @override required final String code,
  @override required final String message,
  final Map<String, Object?> details = const <String, Object?>{},
}) implements ManagementCodedFailure {
  @override
  String toString() => message;
}

class MobileRuntimeClient._(
  this._channel, {
  this._requestTimeout = _defaultRequestTimeout,
  final Duration _transportCloseTimeout = _defaultTransportCloseTimeout,
}) with
        MobileRuntimeWorkspaceSidebarClient,
        MobileRuntimeWorkspaceClient,
        MobileRuntimeProjectClient,
        MobileRuntimeClientHostTools,
        MobileRuntimeClientRelay,
        MobileRuntimeDictationRequests,
        MobileRuntimeTerminalRequests,
        MobileRuntimeTerminalOutputResync,
        MobileRuntimeCodexWorkspaceRequests,
        MobileRuntimeWorkspaceUploadRequests,
        MobileRuntimeWorkspaceZipRequests,
        MobileRuntimeWorkspaceEntryDetailsRequests,
        MobileRuntimeDesktopNavigationRequests,
        MobileRuntimeAgentActivityRequests,
        MobileRuntimeLanguageNavigationRequests,
        MobileRuntimeCommittedAiReviewRequests,
        MobileRuntimeGitPartialStageRequests,
        MobileRuntimeHostedReviewRequests,
        MobileRuntimeNestedGitRequests
    implements
        MobileTerminalClient,
        MobileTerminalOutputControl,
        MobileWorkspaceClient,
        MobileAgentTitleClient,
        MobileAutomaticTabTitleClient,
        MobileCodexWorkspaceClient {
  this {
    _subscription = _channel.stream.listen(
      _handleMessage,
      onError: _handleSocketError,
      onDone: _handleSocketClosed,
    );
  }

  new forTesting(
    WebSocketChannel channel, {
    Duration requestTimeout = _defaultRequestTimeout,
    Duration transportCloseTimeout = _defaultTransportCloseTimeout,
  }) : this._(
         channel,
         requestTimeout: requestTimeout,
         transportCloseTimeout: transportCloseTimeout,
       );

  static Future<MobileRuntimeClient> connect(
    String endpoint, {
    Duration connectTimeout = _defaultRequestTimeout,
    String? endpointNetwork,
    String? serverCertificateSha256,
  }) => _connectDirectTransport(
    endpoint,
    connectTimeout: connectTimeout,
    endpointNetwork: endpointNetwork,
    serverCertificateSha256: serverCertificateSha256,
  );

  static Future<MobileRuntimeClient> connectRelay({
    required CloudRelayGrant grant,
    required RelayIdentity identity,
    Future<CloudRelayGrant> Function()? requestGrant,
  }) => _connectRelayTransport(
    grant: grant,
    identity: identity,
    requestGrant: requestGrant,
  );

  static Future<PairedDeviceCredentials> pairDevice(
    PairingOffer offer, {
    String? deviceName,
  }) => _pairDirectDevice(offer, deviceName: deviceName);

  @override
  final WebSocketChannel _channel;
  @override
  final Duration _requestTimeout;

  final Map<int, Completer<Object?>> _pending = <int, Completer<Object?>>{};
  final _replyObservers = <int, void Function(Object?)>{};
  final _unclaimedTerminalOutputs = <_TerminalAttachmentOutput>{};
  final StreamController<MobileRuntimeEvent> _events =
      StreamController<MobileRuntimeEvent>.broadcast();
  final StreamController<MobileTerminalOutputEvent> _terminalOutput =
      StreamController<MobileTerminalOutputEvent>.broadcast();
  final StreamController<(Object, StackTrace?)> _connectionFailures =
      StreamController<(Object, StackTrace?)>.broadcast(sync: true);

  late final StreamSubscription<Object?> _subscription;
  int _nextRequestId = 1;
  bool _disposed = false;
  Future<void>? _disposeFuture;
  DateTime? lastActivityAt;
  Object? _closedError;
  StackTrace? _closedStackTrace;
  Set<String> _runtimeCapabilities = const <String>{};
  bool _binaryFrames = false;
  int? _negotiatedProtocolVersion;
  int? get negotiatedProtocolVersion => _negotiatedProtocolVersion;
  CloudRelayGrant? _relayGrant;
  Future<CloudRelayGrant> Function()? _requestRelayGrant;
  Timer? _relayRenewalTimer;
  Timer? _relayExpiryTimer;
  int _relayRenewalRetryIndex = 0;
  ConnectionAttempt? _renewalAttempt;
  Completer<Map<String, Object?>>? _relayAuthorizationReply;
  int _relayAuthorizationId = 0;
  String get transport => _relaySession == null ? 'direct' : 'relay';
  @override
  Stream<MobileRuntimeEvent> get events => _events.stream;
  @override
  Stream<MobileTerminalOutputEvent> get terminalOutput =>
      _terminalOutput.stream;
  Stream<(Object, StackTrace?)> get connectionFailures =>
      _connectionFailures.stream;
  int get debugPendingRequestCount => _pending.length;
  bool get hasPendingRequests => _pending.isNotEmpty;

  @override
  bool get isConnectionUsable => !_disposed && _closedError == null;

  /// The single door onto the terminal output stream, so neither the binary nor
  /// the base64 path can add to a closed controller.
  @override
  void emitTerminalOutput(MobileTerminalOutputEvent event) {
    if (_terminalOutput.isClosed) {
      return;
    }
    _rememberTerminalOutput(event);
    _terminalOutput.add(_markCatchUp(event));
  }

  /// Capabilities advertised by the runtime in the `mobile.hello` response.
  /// Empty until [authenticate] completes.
  @override
  Set<String> get runtimeCapabilities => _runtimeCapabilities;

  bool get supportsWorkspaceWatch =>
      runtimeCapabilities.contains(mobileWorkspaceWatchCapability);

  Future<void> startWorkspaceFileWatch(
    String workspaceId,
    String watchId,
  ) async {
    if (!supportsWorkspaceWatch) {
      throw UnsupportedError('Workspace watch is unavailable');
    }
    final reply = await requestMap('mobile.workspaceWatch.start', {
      'workspaceId': workspaceId,
      'watchId': watchId,
    }, const Duration(seconds: 30));
    if (reply['workspaceId'] != workspaceId || reply['watchId'] != watchId) {
      throw const FormatException('Workspace watch identity mismatch');
    }
  }

  Future<void> stopWorkspaceFileWatch(String watchId) async {
    if (!supportsWorkspaceWatch) return;
    await requestMap('mobile.workspaceWatch.stop', {'watchId': watchId});
  }

  @override
  bool get supportsTabRename =>
      _runtimeCapabilities.contains(mobileTabRenameCapability);
  @override
  bool get supportsTerminalTitles =>
      _runtimeCapabilities.contains(mobileTerminalTitlesCapability);
  @override
  bool get supportsDeferredTerminalInput =>
      _runtimeCapabilities.contains(terminalDeferredInputCapability);
  @override
  bool get supportsTerminalRestart =>
      _runtimeCapabilities.contains(terminalRestartCapability);
  bool get supportsRuntimeRestart =>
      _runtimeCapabilities.contains(runtimeHostRestartCapability);
  bool get supportsPortableSettings =>
      _runtimeCapabilities.contains(mobilePortableSettingsCapability);
  bool get supportsAgentQuotas =>
      _runtimeCapabilities.contains(mobileAgentQuotaCapability);
  @override
  bool get supportsAgentQuotaPartialRefresh =>
      _runtimeCapabilities.contains(mobileAgentQuotaPartialRefreshCapability);
  bool get supportsAgentQuotaClaudeTui =>
      _runtimeCapabilities.contains(mobileAgentQuotaClaudeTuiCapability);
  bool get supportsCodexResetCredits =>
      _runtimeCapabilities.contains(codexResetCreditsCapability);
  bool get supportsHostTools =>
      _runtimeCapabilities.contains(mobileHostToolsCapability);
  bool get supportsCloudEnrollment =>
      _runtimeCapabilities.contains(mobileCloudEnrollmentCapability);
  @override
  bool get supportsPromptImageUpload =>
      _runtimeCapabilities.contains(mobilePromptImageUploadCapability);

  bool get supportsAutomations =>
      _runtimeCapabilities.contains(automationsCapability);
  Future<Map<String, Object?>> authenticate({
    required String deviceId,
    required String deviceToken,
    String? cloudDeviceId,
  }) async {
    // Masked in logs and crash reports from here on: the token authenticates
    // this phone to the runtime, and exported logs are meant to be shareable.
    registerLogSecret(deviceToken);
    _clearTerminalSnapshotCache();
    _gitDiffSnapshot.clear();
    final payload = await requestMap('mobile.hello', <String, Object?>{
      ...mobileHelloProtocolFields,
      'deviceId': deviceId,
      'deviceToken': deviceToken,
      'cloudDeviceId': ?cloudDeviceId,
      'binaryFrames': true,
      'supportedTabKinds': const <String>[],
    });
    _applyHelloCapabilities(payload);
    unawaited(_refreshCrashReportingRuntimeContext());
    return payload;
  }

  Future<String> createCloudEnrollment({
    required Uri expectedCloudOrigin,
  }) async {
    if (!supportsCloudEnrollment) {
      throw StateError('This host does not support account enrollment');
    }
    final payload = await requestMap('mobile.cloudEnrollment.create');
    final origin = payload['cloudBaseUrl'];
    if (origin is! String ||
        normalizeCloudOrigin(origin) !=
            normalizeCloudOrigin(expectedCloudOrigin.toString())) {
      throw StateError(
        'This host uses a different or unknown cloud server. Check Cloud Server settings.',
      );
    }
    return payload.requiredString('code');
  }

  Future<int> refreshCloudSubscriptions() async {
    if (!supportsCloudEnrollment) {
      throw StateError('This host does not support cloud subscriptions');
    }
    final payload = await requestMap('mobile.cloudSubscriptions.refresh');
    return payload.requiredInt('activeSubscriptions');
  }

  Future<MobileRuntimeStatus> mobileStatus() async {
    final payload = await requestMap(
      'mobile.status.get',
      const <String, Object?>{'includeNetworkStatus': false},
    );
    return MobileRuntimeStatus.fromJson(payload);
  }

  Future<RuntimeRestartResult> restartRuntime({bool force = false}) async {
    if (!supportsRuntimeRestart) {
      throw UnsupportedError('Update the runtime to restart it remotely.');
    }
    try {
      final payload = await requestMap('host.restart', <String, Object?>{
        'force': force,
      });
      return RuntimeRestartResult.fromJson(payload);
    } on StateError catch (error) {
      final busy = RuntimeRestartBusyException.tryParse(error);
      if (busy != null) {
        throw busy;
      }
      rethrow;
    }
  }

  @override
  Future<WorkspaceTabSummary> renameTab(String tabId, String title) async {
    final payload = await requestMap('tab.rename', <String, Object?>{
      'id': tabId,
      'title': title,
    });
    return WorkspaceTabSummary.fromJson(payload);
  }

  @override
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) => _requestObserved(type, payload, timeout);

  Future<Object?> _requestObserved(
    String type,
    Map<String, Object?> payload,
    Duration? timeout, {
    void Function(Object?)? onReply,
  }) {
    if (_disposed) {
      throw StateError('Mobile runtime client is disposed.');
    }
    final closedError = _closedError;
    if (closedError != null) {
      return Future<Object?>.error(closedError, _closedStackTrace);
    }
    final id = _nextRequestId++;
    if (_pending.length >= 256) {
      return Future.error(StateError('Too many pending runtime requests.'));
    }
    final completer = Completer<Object?>();
    _pending[id] = completer;
    if (onReply != null) _replyObservers[id] = onReply;
    final encoded = jsonEncode(<String, Object?>{
      'id': id,
      'type': type,
      'payload': payload,
    });
    final historyTiming = MobileGitHistoryWirePerf.begin(type, payload);
    unawaited(
      _sendTransport(encoded).catchError((error, stackTrace) {
        _handleSocketError(error, stackTrace);
      }),
    );
    final effectiveTimeout = timeout ?? _requestTimeout;
    final reply = completer.future.timeout(
      effectiveTimeout,
      onTimeout: () {
        _pending.remove(id);
        _replyObservers.remove(id);
        throw TimeoutException(
          'Mobile runtime request timed out.',
          effectiveTimeout,
        );
      },
    );
    return historyTiming == null ? reply : historyTiming.observe(reply);
  }

  @override
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) async {
    final value = await request(type, payload, timeout);
    return asJsonMap(value);
  }

  // Invoke the observer synchronously while handling the reply frame, not
  // in a continuation that may run after subsequent terminal output.
  @override
  Future<Map<String, Object?>> _requestMapAtReply(
    String type,
    Map<String, Object?> payload,
    void Function(Map<String, Object?>) observer,
  ) async => asJsonMap(
    await _requestObserved(
      type,
      payload,
      null,
      onReply: (value) => observer(asJsonMap(value)),
    ),
  );

  @override
  MobileTerminalAttachmentOutput _openTerminalOutputHandoff(String sessionId) {
    while (_unclaimedTerminalOutputs.length >= 4) {
      _unclaimedTerminalOutputs.first.fail(
        StateError(
          'Too many unclaimed Terminal attachments. Reconnect the tab.',
        ),
      );
    }
    late final _TerminalAttachmentOutput handoff;
    handoff = _TerminalAttachmentOutput(
      terminalOutput.where((event) => event.sessionId == sessionId),
      onClaimOrRelease: () => _unclaimedTerminalOutputs.remove(handoff),
    );
    _unclaimedTerminalOutputs.add(handoff);
    return handoff;
  }

  void _discardUnclaimedTerminalOutputs() {
    for (final handoff in _unclaimedTerminalOutputs.toList()) {
      handoff.fail(const RuntimeConnectionLost());
    }
    _unclaimedTerminalOutputs.clear();
  }

  @override
  Future<List<Object?>> requestList(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
  ]) async {
    final value = await request(type, payload);
    if (value is List<Object?>) {
      return value;
    }
    if (value is List) {
      return List<Object?>.from(value);
    }
    return const <Object?>[];
  }

  void _handleMessage(Object? raw) {
    if (!isConnectionUsable) return;
    lastActivityAt = DateTime.now().toUtc();
    if (_handleRelayControl(raw)) return;
    if (_relayHandshake != null) {
      unawaited(_handleRelayHandshakeMessage(raw));
      return;
    }
    if (_relaySession != null) {
      unawaited(_handleRelayMessage(raw));
      return;
    }
    _handleDecodedMessage(raw);
  }

  Future<void> _sendTransport(String encoded) async {
    final session = _relaySession;
    if (session == null) {
      _channel.sink.add(encoded);
      return;
    }
    final payload = await session.seal(utf8.encode(encoded));
    if (!isConnectionUsable) return;
    for (final fragment in fragmentRelayPayload(payload)) {
      _channel.sink.add(wrapRelayFrame(_relayClientId!, fragment));
    }
  }

  void _applyHelloCapabilities(Map<String, Object?> payload) {
    // A successful direct or relay hello starts a new authenticated scope.
    _clearTerminalSnapshotCache();
    try {
      _negotiatedProtocolVersion = negotiatedMobileProtocolVersion(payload);
    } on FormatException {
      // Never keep an authenticated transport or stale capabilities after an
      // explicitly incompatible or malformed negotiation reply.
      _negotiatedProtocolVersion = null;
      _runtimeCapabilities = const <String>{};
      _binaryFrames = false;
      unawaited(dispose());
      rethrow;
    }
    _runtimeCapabilities = payload.stringList('runtimeCapabilities').toSet();
    // A legacy Host may omit binaryFrames and keep using JSON/base64.
    _binaryFrames = payload['binaryFrames'] == true;
  }

  @override
  void _applyRelayCapabilities(Map<String, Object?> payload) {
    _applyHelloCapabilities(payload);
    _startRelayRenewal();
  }

  @override
  void _handleDecodedMessage(Object? raw) {
    if (!isConnectionUsable) return;
    // Relay control responses are decrypted into bytes even though direct
    // WebSockets normally carry them as text. Recognize JSON first because a
    // large JSON object can otherwise look like a valid binary output frame.
    if (_binaryFrames && raw is List<int> && !looksLikeJsonBytes(raw)) {
      final output = decodeMobileBinaryOutput(raw);
      if (output != null) {
        emitTerminalOutput(output);
      }
      return;
    }
    final decoded = switch (raw) {
      String text => jsonDecode(text),
      List<int> bytes => jsonDecode(utf8.decode(bytes)),
      _ => null,
    };
    final message = asJsonMap(decoded);
    final event = message['event'];
    if (event is String) {
      final payload = asJsonMap(message['payload']);
      if (!_events.isClosed) {
        _events.add(MobileRuntimeEvent(event, payload));
      }
      if (event == 'output') {
        final sessionId = payload['sessionId'];
        final encoded = payload['dataBase64'];
        if (sessionId is String && encoded is String && encoded.isNotEmpty) {
          emitTerminalOutput(
            MobileTerminalOutputEvent(sessionId, base64Decode(encoded)),
          );
        }
      } else if (event == 'outputResyncRequired') {
        handleOutputResyncRequired(payload);
      } else if (event == 'outputCatchUp') {
        _handleOutputCatchUp(payload);
      }
      return;
    }
    final id = message['id'];
    if (id is! int) {
      return;
    }
    final completer = _pending.remove(id);
    final observer = _replyObservers.remove(id);
    if (completer == null || completer.isCompleted) {
      return;
    }
    if (message['ok'] == true) {
      try {
        observer?.call(message['payload']);
        completer.complete(message['payload']);
      } on Object catch (error, stackTrace) {
        completer.completeError(error, stackTrace);
      }
    } else {
      final errorMessage =
          (message['error'] as String?) ?? 'Mobile runtime error.';
      final errorCode = message['errorCode'];
      if (errorCode is String) {
        final rawDetails = message['errorDetails'];
        completer.completeError(
          MobileRuntimeConflictException(
            code: errorCode,
            message: errorMessage,
            details: rawDetails is Map
                ? Map<String, Object?>.from(rawDetails)
                : const <String, Object?>{},
          ),
        );
      } else {
        completer.completeError(
          StateError(managementHostSentence(message['notice'], errorMessage)),
        );
      }
    }
  }

  @override
  void _handleSocketError(Object error, [StackTrace? stackTrace]) {
    // Drop in-flight proofs, but keep the bytes. A backgrounded phone loses
    // the socket; the next connection still has to prove this prefix to the
    // host instead of replaying the whole terminal.
    _invalidateTerminalSnapshotEpoch();
    _stopRelayRenewal();
    _relayFragmentTimer?.cancel();
    _relayFragments.clear();
    // The single funnel every transport failure passes through, and the most
    // common thing a user reports about this app.
    final normalized = normalizeHostConnectionError(error);
    final firstFailure = _closedError == null;
    CrashReporting.clearRuntimeContext(this);
    Logger('MobileRuntimeClient').warning(
      'runtime connection failed with ${_pending.length} pending requests',
      error,
      stackTrace,
    );
    _closedError ??= normalized;
    _closedStackTrace ??= stackTrace;
    if (firstFailure && !_connectionFailures.isClosed) {
      _connectionFailures.add((normalized, stackTrace));
    }
    final handshake = _relayHandshake;
    if (handshake != null && !handshake.isCompleted) {
      handshake.completeError(error, stackTrace);
    }
    for (final completer in _pending.values) {
      if (!completer.isCompleted) {
        completer.completeError(normalized, stackTrace);
      }
    }
    _pending.clear();
    _replyObservers.clear();
    _discardUnclaimedTerminalOutputs();
    // Both lanes end here so listeners can tell a dead socket from an idle
    // terminal. A half-open connection produces no error of its own, so a
    // client that stays silently open looks exactly like one with nothing to
    // deliver. `close` is idempotent, so `dispose` closing them again is fine.
    unawaited(_events.close());
    unawaited(_terminalOutput.close());
  }
}
