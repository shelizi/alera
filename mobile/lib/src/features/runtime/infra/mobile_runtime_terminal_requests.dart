part of 'mobile_runtime_client.dart';

/// The terminal verbs of the gateway protocol: listing a workspace's tabs,
/// minting and attaching sessions, and the input/viewport RPCs.
mixin MobileRuntimeTerminalRequests
    implements
        MobileObservedTerminalTermination,
        MobileVerifiedAgentInterruptClient,
        MobileVerifiedAgentSteerClient,
        MobileScopedTerminalViewLeaseClient {
  // Retain only two raw, authenticated attachment snapshots (maximum
  // 4 MiB each), never hidden PTYs or live emulator state. The map belongs
  // to this one authenticated transport and is cleared on disconnect.
  final _terminalSnapshotCache = <String, _CachedTerminalSnapshot>{};
  static const _maxTerminalSnapshotBytes = 4 * 1024 * 1024;
  static const _maxTerminalSnapshots = 2;

  bool get isConnectionUsable;
  Set<String> get runtimeCapabilities;

  Future<Map<String, Object?>> _requestMapAtReply(
    String type,
    Map<String, Object?> payload,
    void Function(Map<String, Object?>) observer,
  );

  MobileTerminalAttachmentOutput _openTerminalOutputHandoff(String sessionId);

  Future<(Map<String, Object?>, MobileTerminalAttachmentOutput?)>
  _requestAttachmentAtReply(
    String type,
    String tabId,
    Map<String, Object?> fields,
  ) async {
    // Snapshot-prefix support alone does not guarantee the ordering of
    // relay output and control replies. Negotiate that contract separately.
    if (!runtimeCapabilities.contains(mobileTerminalOrderedAttachCapability)) {
      return (await requestMap(type, fields), null);
    }
    MobileTerminalAttachmentOutput? handoff;
    try {
      final payload = await _requestMapAtReply(type, fields, (reply) {
        final tab = reply.mapValue('tab');
        final attachment = reply.mapValue('attachment');
        final sessionId = attachment['sessionId'];
        if (tab['id'] != tabId ||
            sessionId is! String ||
            sessionId.isEmpty ||
            attachment['delta'] == true) {
          throw const FormatException('Invalid ordered terminal attachment.');
        }
        handoff = _openTerminalOutputHandoff(sessionId);
      });
      return (payload, handoff);
    } on Object {
      handoff?.discard();
      rethrow;
    }
  }

  Future<MobileTerminalSession> _attachWithSnapshotPrefix(
    String tabId,
    Map<String, Object?> fields,
  ) async {
    final supported = runtimeCapabilities.contains(
      mobileTerminalSnapshotPrefixCapability,
    );
    // Capture the exact proof sent by this request; a concurrent attach or
    // eviction must never substitute a different cache entry on readback.
    final cached = supported ? _terminalSnapshotCache.remove(tabId) : null;
    if (cached != null) _terminalSnapshotCache[tabId] = cached;
    final (payload, handoff) = await _requestAttachmentAtReply(
      'terminal.attach',
      tabId,
      <String, Object?>{
        ...fields,
        if (cached != null) 'snapshotPrefix': cached.proof,
      },
    );
    final rawAttachment = payload.mapValue('attachment');
    final reused = rawAttachment['snapshotReusedBytes'];
    try {
      final session = _sessionWithHandoff(payload, handoff);
      if (reused != null) {
        final attachment = session.attachment;
        if (cached == null ||
            reused is! int ||
            reused != cached.bytes.length ||
            session.tab.id != tabId ||
            attachment.sessionId != cached.sessionId ||
            attachment.snapshotCols != cached.cols ||
            attachment.snapshotRows != cached.rows ||
            attachment.created ||
            rawAttachment['delta'] != false ||
            rawAttachment['snapshotBase64'] is! String ||
            reused + attachment.snapshot.length > _maxTerminalSnapshotBytes) {
          throw const FormatException(
            'Invalid terminal snapshot prefix response.',
          );
        }
        final bytes = attachment.snapshot.isEmpty
            ? cached.bytes
            : (Uint8List(reused + attachment.snapshot.length)
                    ..setAll(0, cached.bytes)
                    ..setAll(reused, attachment.snapshot))
                  .asUnmodifiableView();
        return _rememberTerminalSnapshot(
          tabId,
          session,
          bytes,
          supported: supported,
          prior: attachment.snapshot.isEmpty ? cached : null,
        );
      }
      return _rememberTerminalSnapshot(
        tabId,
        session,
        session.attachment.snapshot,
        supported: supported,
      );
    } on Object {
      // A malformed acknowledgement cannot be treated as a complete
      // snapshot. A later explicit reattach starts from a full snapshot.
      handoff?.discard();
      _terminalSnapshotCache.remove(tabId);
      rethrow;
    }
  }

  MobileTerminalSession _rememberTerminalSnapshot(
    String tabId,
    MobileTerminalSession session,
    List<int> snapshot, {
    required bool supported,
    _CachedTerminalSnapshot? prior,
  }) {
    final attachment = session.attachment;
    final cols = attachment.snapshotCols;
    final rows = attachment.snapshotRows;
    _terminalSnapshotCache.remove(tabId);
    if (!supported ||
        !isConnectionUsable ||
        session.tab.id != tabId ||
        snapshot.isEmpty ||
        snapshot.length > _maxTerminalSnapshotBytes ||
        cols == null ||
        rows == null) {
      // Reconstruction must remain correct even if the connection closed
      // after the response arrived. Retention is optional, reconstruction isn't.
      return identical(snapshot, attachment.snapshot)
          ? session
          : _sessionWithSnapshot(session, snapshot);
    }
    final entry =
        prior ??
        _CachedTerminalSnapshot(
          sessionId: attachment.sessionId,
          cols: cols,
          rows: rows,
          bytes: snapshot is Uint8List
              ? snapshot.asUnmodifiableView()
              : Uint8List.fromList(snapshot).asUnmodifiableView(),
        );
    _terminalSnapshotCache[tabId] = entry;
    while (_terminalSnapshotCache.length > _maxTerminalSnapshots) {
      _terminalSnapshotCache.remove(_terminalSnapshotCache.keys.first);
    }
    return _sessionWithSnapshot(session, entry.bytes);
  }

  MobileTerminalSession _sessionWithHandoff(
    Map<String, Object?> payload,
    MobileTerminalAttachmentOutput? handoff,
  ) {
    try {
      final parsed = MobileTerminalSession.fromJson(payload);
      return MobileTerminalSession(
        tab: parsed.tab,
        attachment: parsed.attachment,
        outputHandoff: handoff,
      );
    } on Object {
      handoff?.discard();
      rethrow;
    }
  }

  MobileTerminalSession _sessionWithSnapshot(
    MobileTerminalSession session,
    List<int> snapshot,
  ) {
    final attachment = session.attachment;
    return MobileTerminalSession(
      tab: session.tab,
      outputHandoff: session.outputHandoff,
      attachment: MobileTerminalAttachment(
        sessionId: attachment.sessionId,
        created: attachment.created,
        running: attachment.running,
        snapshot: snapshot,
        snapshotCols: attachment.snapshotCols,
        snapshotRows: attachment.snapshotRows,
      ),
    );
  }

  @override
  bool get supportsNamedTerminalViewLease =>
      runtimeCapabilities.contains(terminalNamedViewLeaseCapability);

  @override
  bool get supportsVerifiedAgentInterrupt =>
      runtimeCapabilities.contains(mobileAgentInterruptCapability);

  @override
  Future<void> interruptObservedAgent(AgentPresenceSummary presence) async {
    if (!supportsVerifiedAgentInterrupt) {
      throw UnsupportedError('Update the Host for verified Agent interrupts.');
    }
    if (!presence.canInterrupt ||
        presence.terminalSessionId.isEmpty ||
        presence.workspaceId.isEmpty ||
        presence.tabId.isEmpty ||
        presence.agentType.isEmpty) {
      throw StateError('Refresh the active Agent before interrupting.');
    }
    await request('mobile.agent.interruptVerified', {
      'sessionId': presence.terminalSessionId,
      'expectedWorkspaceId': presence.workspaceId,
      'expectedTabId': presence.tabId,
      'expectedAgentType': presence.agentType,
      'expectedState': presence.state,
      'expectedStateStartedAt': presence.stateStartedAtRevision,
    });
  }

  @override
  bool get supportsVerifiedAgentSteer =>
      runtimeCapabilities.contains(mobileAgentSteerCapability);

  @override
  Future<void> steerObservedAgent(
    AgentPresenceSummary presence,
    String prompt,
  ) async {
    if (!supportsVerifiedAgentSteer) {
      throw UnsupportedError('Update the Host for direct Agent instructions.');
    }
    if (!presence.canSteer) {
      throw StateError('Refresh and select an idle Agent conversation.');
    }
    if (!isValidMobileAgentInstruction(prompt)) {
      throw ArgumentError(
        'Enter text up to 4 KiB without terminal control characters.',
      );
    }
    await request('mobile.agent.steerVerified', {
      'sessionId': presence.terminalSessionId,
      'expectedWorkspaceId': presence.workspaceId,
      'expectedTabId': presence.tabId,
      'expectedAgentType': presence.agentType,
      'expectedState': presence.state,
      'expectedStateStartedAt': presence.stateStartedAtRevision,
      'expectedConversationId': presence.contextOwner!.conversationId,
      'prompt': prompt,
    });
  }

  Future<void>? _probeAttempt;
  final Map<String, String> _pendingTerminateMutationIds = <String, String>{};
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload,
    Duration? timeout,
  ]);

  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload,
    Duration? timeout,
  ]);

  Future<List<Object?>> requestList(
    String type, [
    Map<String, Object?> payload,
  ]);

  /// Reuses `mobile.status.get`, which the runtime answers without touching a
  /// session, so a foreground check costs one round trip and cannot disturb a
  /// terminal that is working.
  Future<void> probeConnection() {
    final pending = _probeAttempt;
    if (pending != null) return pending;
    late final Future<void> attempt;
    attempt =
        request('mobile.status.get', const <String, Object?>{
          'includeNetworkStatus': false,
        }, const Duration(seconds: 4)).then<void>((_) {}).whenComplete(() {
          if (identical(_probeAttempt, attempt)) _probeAttempt = null;
        });
    _probeAttempt = attempt;
    return attempt;
  }

  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async {
    final payload = await requestList('tab.list', <String, Object?>{
      'workspaceId': workspaceId,
    });
    return <WorkspaceTabSummary>[
      for (final item in payload)
        if (asJsonMap(item).isNotEmpty)
          WorkspaceTabSummary.fromJson(asJsonMap(item)),
    ];
  }

  Future<MobileTerminalSession> createTerminal(
    String workspaceId, {
    String? title,
    int cols = defaultTerminalCols,
    int rows = defaultTerminalRows,
    bool autoCloseOnSuccess = false,
  }) async {
    final payload = await requestMap('terminal.create', <String, Object?>{
      'workspaceId': workspaceId,
      'title': title ?? 'Mobile Terminal',
      'cols': cols,
      'rows': rows,
      if (autoCloseOnSuccess) 'autoCloseOnSuccess': true,
    });
    return MobileTerminalSession.fromJson(payload);
  }

  Future<MobileTerminalSession> attachTerminal(
    String tabId, {
    int? cols,
    int? rows,
  }) async {
    // Omitted rather than defaulted: the host reads a stated viewport as a
    // resize of the live PTY, and a placeholder there is a resize to a size
    // nobody is looking at. An older host still falls back to 80x24 for an
    // absent viewport, so it keeps behaving as it does today.
    return _attachWithSnapshotPrefix(tabId, <String, Object?>{
      'tabId': tabId,
      'cols': ?cols,
      'rows': ?rows,
    });
  }

  @override
  Future<MobileTerminalSession> attachTerminalWithViewLease(
    String tabId, {
    required String viewLeaseId,
    int? cols,
    int? rows,
  }) async {
    if (!supportsNamedTerminalViewLease) {
      throw StateError(
        'This Host does not verify named mobile Terminal views.',
      );
    }
    if (viewLeaseId.trim().isEmpty) {
      throw StateError('A mobile Terminal view lease cannot be empty.');
    }
    return _attachWithSnapshotPrefix(tabId, <String, Object?>{
      'tabId': tabId,
      'viewLeaseId': viewLeaseId,
      'cols': ?cols,
      'rows': ?rows,
    });
  }

  Future<MobileTerminalSession> restartTerminal(
    String tabId, {
    String? sessionId,
    int cols = defaultTerminalCols,
    int rows = defaultTerminalRows,
  }) async {
    _terminalSnapshotCache.remove(tabId);
    final (payload, handoff) = await _requestAttachmentAtReply(
      'terminal.restart',
      tabId,
      <String, Object?>{
        'tabId': tabId,
        'sessionId': ?sessionId,
        'cols': cols,
        'rows': rows,
      },
    );
    return _sessionWithHandoff(payload, handoff);
  }

  @override
  Future<MobileTerminalSession> restartTerminalWithViewLease(
    String tabId, {
    required String viewLeaseId,
    String? sessionId,
    int cols = defaultTerminalCols,
    int rows = defaultTerminalRows,
  }) async {
    if (!supportsNamedTerminalViewLease) {
      throw StateError(
        'This Host does not verify named mobile Terminal views.',
      );
    }
    if (viewLeaseId.trim().isEmpty) {
      throw StateError('Restart requires the same named phone Terminal view.');
    }
    _terminalSnapshotCache.remove(tabId);
    final (payload, handoff) = await _requestAttachmentAtReply(
      'terminal.restart',
      tabId,
      <String, Object?>{
        'tabId': tabId,
        'sessionId': ?sessionId,
        'viewLeaseId': viewLeaseId,
        'cols': cols,
        'rows': rows,
      },
    );
    return _sessionWithHandoff(payload, handoff);
  }

  Future<void> writeTerminal(
    String sessionId,
    List<int> bytes, {
    bool bracketedPaste = false,
    bool deferredEnter = false,
  }) async {
    // An empty write still means something with a deferred Enter: that is how
    // the host is asked for a bare submit.
    if (bytes.isEmpty && !deferredEnter) {
      return;
    }
    await request('write', <String, Object?>{
      'sessionId': sessionId,
      'dataBase64': base64Encode(bytes),
      // Omitted when false so an older host sees the payload it sees today.
      if (bracketedPaste) 'bracketedPaste': true,
      if (deferredEnter) 'deferredEnter': true,
    });
  }

  Future<void> resizeTerminal(String sessionId, int cols, int rows) async {
    await request('resize', <String, Object?>{
      'sessionId': sessionId,
      'cols': cols,
      'rows': rows,
    });
  }

  Future<void> detachTerminal(String sessionId) async {
    await request('detach', <String, Object?>{'sessionId': sessionId});
  }

  @override
  Future<void> detachTerminalWithViewLease(
    String sessionId, {
    required String viewLeaseId,
  }) async {
    if (!supportsNamedTerminalViewLease) {
      throw StateError(
        'This Host does not verify named mobile Terminal views.',
      );
    }
    if (viewLeaseId.trim().isEmpty) {
      throw StateError('Mobile detach requires its original view lease.');
    }
    await request('detach', <String, Object?>{
      'sessionId': sessionId,
      'viewLeaseId': viewLeaseId,
    });
  }

  Future<void> terminateSession(String sessionId) async {
    _terminalSnapshotCache.removeWhere(
      (_, entry) => entry.sessionId == sessionId,
    );
    final clientMutationId = _pendingTerminateMutationIds.putIfAbsent(
      sessionId,
      _newClientMutationId,
    );
    await request('terminate', <String, Object?>{
      'sessionId': sessionId,
      'clientMutationId': clientMutationId,
    });
    _pendingTerminateMutationIds.remove(sessionId);
  }

  @override
  Future<void> terminateObservedTerminal(WorkspaceTabSummary tab) async {
    if (!tab.isTerminal) {
      throw StateError('Only terminal tabs have a PTY to terminate.');
    }
    if (tab.hasTransferEvidence) {
      // Terminating the process before a guarded tab.remove destroys the
      // original PTY instance evidence; corrupt transfer metadata is worse.
      throw StateError(
        'Transferred Terminal must close through the view-bound tab.remove transaction.',
      );
    }
    final sessionId = tab.terminalSessionId;
    final mutationId = _pendingTerminateMutationIds.putIfAbsent(
      sessionId,
      _newClientMutationId,
    );
    // The tab/workspace/receipt all come from the original visible snapshot.
    // Never replace them with the newest Host owner on retry: an A->B->A
    // transfer may have made that old window stale despite matching ids.
    await request('terminate', <String, Object?>{
      'sessionId': sessionId,
      'expectedWorkspaceId': tab.workspaceId,
      'expectedTabId': tab.id,
      'clientMutationId': mutationId,
    });
    _pendingTerminateMutationIds.remove(sessionId);
  }
}

class _CachedTerminalSnapshot {
  _CachedTerminalSnapshot({
    required this.sessionId,
    required this.cols,
    required this.rows,
    required this.bytes,
  }) : digest = sha256.convert(bytes).toString();

  final String sessionId;
  final int cols;
  final int rows;
  final Uint8List bytes;
  final String digest;

  Map<String, Object?> get proof => {
    'sessionId': sessionId,
    'cols': cols,
    'rows': rows,
    'bytes': bytes.length,
    'sha256': digest,
  };
}
