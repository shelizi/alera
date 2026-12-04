part of 'mobile_runtime_client.dart';

/// The terminal verbs of the gateway protocol: listing a workspace's tabs,
/// minting and attaching sessions, and the input/viewport RPCs.
mixin MobileRuntimeTerminalRequests
    implements
        MobileObservedTerminalTermination,
        MobileVerifiedAgentInterruptClient,
        MobileScopedTerminalViewLeaseClient {
  Set<String> get runtimeCapabilities;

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
    final payload = await requestMap('terminal.attach', <String, Object?>{
      'tabId': tabId,
      'cols': ?cols,
      'rows': ?rows,
    });
    return MobileTerminalSession.fromJson(payload);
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
    final payload = await requestMap('terminal.attach', <String, Object?>{
      'tabId': tabId,
      'viewLeaseId': viewLeaseId,
      'cols': ?cols,
      'rows': ?rows,
    });
    return MobileTerminalSession.fromJson(payload);
  }

  Future<MobileTerminalSession> restartTerminal(
    String tabId, {
    String? sessionId,
    int cols = defaultTerminalCols,
    int rows = defaultTerminalRows,
  }) async {
    final payload = await requestMap('terminal.restart', <String, Object?>{
      'tabId': tabId,
      'sessionId': ?sessionId,
      'cols': cols,
      'rows': rows,
    });
    return MobileTerminalSession.fromJson(payload);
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
    final payload = await requestMap('terminal.restart', <String, Object?>{
      'tabId': tabId,
      'sessionId': ?sessionId,
      'viewLeaseId': viewLeaseId,
      'cols': cols,
      'rows': rows,
    });
    return MobileTerminalSession.fromJson(payload);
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
