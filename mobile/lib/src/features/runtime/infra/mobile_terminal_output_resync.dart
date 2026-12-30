part of 'mobile_runtime_client.dart';

/// Recovers from the host pausing this client's output lane.
///
/// The host's per-client terminal queue is bounded, and one frame it cannot
/// accept parks the client in the session's paused set. Nothing clears that on
/// its own: the only ways out are this resume request and a fresh attach, which
/// is why the terminal used to stay frozen on old content until the user left
/// the screen and came back. The host asks with `outputResyncRequired` and
/// re-arms that ask every few milliseconds until the client answers, so the
/// answer has to be idempotent per session.
mixin MobileRuntimeTerminalOutputResync implements MobileTerminalOutputControl {
  final Map<String, Future<void>> _pendingOutputResyncs =
      <String, Future<void>>{};

  /// Sessions paused on purpose. The Host cannot tell them from a full queue
  /// that was reported just before, and answering that would end the pause.
  final Set<String> _pausedOutputs = <String>{};

  /// Sessions whose resume was asked for and not answered yet. The Host sends
  /// what was missed before its reply and everything newer after it.
  final Set<String> _catchingUpOutputs = <String>{};

  /// Sessions whose Host says that what it sends now is old. Over the Relay
  /// missed output also comes after the reply, or without being asked for. An
  /// older Host never says so and sends all of it before the reply.
  final Set<String> _staleOutputs = <String>{};

  Future<Map<String, Object?>> _requestMapAtReply(
    String type,
    Map<String, Object?> payload,
    void Function(Map<String, Object?>) observer,
  );

  void emitTerminalOutput(MobileTerminalOutputEvent event);

  bool get isConnectionUsable;

  void handleOutputResyncRequired(Map<String, Object?> payload) {
    final sessionId = payload['sessionId'];
    if (sessionId is! String || sessionId.isEmpty || !isConnectionUsable) {
      return;
    }
    if (_pausedOutputs.contains(sessionId)) return;
    // The host retries until it sees the resume, so without this the retries
    // would each open their own request.
    if (_pendingOutputResyncs.containsKey(sessionId)) {
      return;
    }
    late final Future<void> resync;
    resync = _resumeOutput(sessionId).whenComplete(() {
      if (identical(_pendingOutputResyncs[sessionId], resync)) {
        _pendingOutputResyncs.remove(sessionId);
      }
    });
    _pendingOutputResyncs[sessionId] = resync;
  }

  @override
  Future<void> setTerminalOutputPaused(String sessionId, bool paused) async {
    if (paused) {
      _pausedOutputs.add(sessionId);
      try {
        await _requestMapAtReply('setOutputPaused', <String, Object?>{
          'sessionId': sessionId,
          'paused': true,
        }, (_) {});
      } on TimeoutException {
        // The Host may still carry it out, so it counts until the resume.
        rethrow;
      } on Object {
        _pausedOutputs.remove(sessionId);
        rethrow;
      }
      return;
    }
    _pausedOutputs.remove(sessionId);
    _catchingUpOutputs.add(sessionId);
    try {
      await _requestOutputResume(sessionId);
    } finally {
      _catchingUpOutputs.remove(sessionId);
    }
  }

  void _forgetOutputPause(String sessionId) {
    _pausedOutputs.remove(sessionId);
    _catchingUpOutputs.remove(sessionId);
  }

  void _handleOutputCatchUp(Map<String, Object?> payload) {
    final sessionId = payload['sessionId'];
    if (sessionId is! String) return;
    if (payload['active'] == true) {
      _staleOutputs.add(sessionId);
    } else {
      _staleOutputs.remove(sessionId);
    }
  }

  void _forgetStaleOutput(String sessionId) => _staleOutputs.remove(sessionId);

  MobileTerminalOutputEvent _markCatchUp(MobileTerminalOutputEvent event) =>
      event.replacesScrollback ||
          !(_catchingUpOutputs.contains(event.sessionId) ||
              _staleOutputs.contains(event.sessionId))
      ? event
      : MobileTerminalOutputEvent(event.sessionId, event.data, catchesUp: true);

  Future<void> _requestOutputResume(String sessionId) => _requestMapAtReply(
    'setOutputPaused',
    <String, Object?>{'sessionId': sessionId, 'paused': false},
    (payload) {
      // Here and not after the await, which later frames could overtake.
      _catchingUpOutputs.remove(sessionId);
      // The ordered Host reply itself is the snapshot boundary. Emit
      // replacement here, before any later live frame can reach the stream.
      if (payload['delta'] == true) return;
      _staleOutputs.remove(sessionId);
      final encoded = payload['snapshotBase64'];
      if (encoded is! String) return;
      emitTerminalOutput(
        MobileTerminalOutputEvent(
          sessionId,
          base64Decode(encoded),
          replacesScrollback: true,
          snapshotCols: payload.optionalPositiveInt('snapshotCols'),
          snapshotRows: payload.optionalPositiveInt('snapshotRows'),
        ),
      );
    },
  );

  Future<void> _resumeOutput(String sessionId) async {
    try {
      await _requestOutputResume(sessionId);
    } on Object catch (error, stackTrace) {
      // The host re-arms its own retry, so a failed attempt is picked up by the
      // next event rather than looped here. It is still recorded: a resync that
      // keeps failing shows up as missing terminal output, which is otherwise
      // very hard to explain after the fact.
      Logger('MobileTerminalResync').warning(
        'failed to resynchronise output for session $sessionId',
        error,
        stackTrace,
      );
    }
  }
}
