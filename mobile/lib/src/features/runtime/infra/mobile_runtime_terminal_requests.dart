part of 'mobile_runtime_client.dart';

/// The terminal verbs of the gateway protocol: listing a workspace's tabs,
/// minting and attaching sessions, and the input/viewport RPCs.
mixin MobileRuntimeTerminalRequests
    implements
        MobileObservedTerminalTermination,
        MobileVerifiedAgentInterruptClient,
        MobileVerifiedAgentSteerClient,
        MobileScopedTerminalViewLeaseClient,
        MobileTerminalHistoryPageClient,
        MobileTerminalCacheControl {
  // Retain up to eight smaller candidates within the old 8 MiB byte budget.
  // Attach recency determines eviction; unsolicited output does not promote
  // an inactive tab. Live suffixes count against both byte limits.
  final _terminalSnapshotCache = <String, _CachedTerminalSnapshot>{};
  static const _maxTerminalSnapshotBytes = 4 * 1024 * 1024;
  static const _maxTerminalSnapshots = 8;
  static const _maxTerminalCacheBytes = 8 * 1024 * 1024;
  bool get _supportsLargeTerminalSnapshots =>
      runtimeCapabilities.contains(mobileTerminalSnapshotPrefixCapability) &&
      runtimeCapabilities.contains(mobileTerminalLargeSnapshotPrefixCapability);
  int get _terminalSnapshotByteLimit => _supportsLargeTerminalSnapshots
      ? mobileTerminalLargeSnapshotMaxBytes
      : _maxTerminalSnapshotBytes;
  int get _terminalSnapshotTotalLimit => _supportsLargeTerminalSnapshots
      ? mobileTerminalLargeSnapshotTotalBytes
      : _maxTerminalCacheBytes;
  int _terminalSnapshotEpoch = 0;
  Object _terminalHistoryScope = Object();
  int _terminalSnapshotRetentionEpoch = 0;

  @override
  void discardTerminalSnapshotCache() {
    _terminalSnapshotRetentionEpoch++;
    _terminalSnapshotCache.clear();
  }

  void _invalidateTerminalSnapshotEpoch() {
    _terminalSnapshotEpoch++;
    _terminalHistoryScope = Object();
  }

  void _clearTerminalSnapshotCache() {
    _invalidateTerminalSnapshotEpoch();
    discardTerminalSnapshotCache();
  }

  /// Moves retained snapshot proofs off a socket that is about to close.
  /// The host still checks the hash, so a stale proof becomes a full snapshot
  /// rather than a spliced history.
  TerminalSnapshotRetention? detachTerminalSnapshotRetention() {
    if (_terminalSnapshotCache.isEmpty) return null;
    final retained = TerminalSnapshotRetention._(
      Map<String, _CachedTerminalSnapshot>.of(_terminalSnapshotCache),
    );
    _terminalSnapshotCache.clear();
    return retained;
  }

  void installTerminalSnapshotRetention(TerminalSnapshotRetention? retention) {
    if (retention == null || !isConnectionUsable) return;
    for (final entry in retention._entries.entries) {
      _terminalSnapshotCache.putIfAbsent(entry.key, () => entry.value);
    }
    _trimTerminalSnapshotCache();
  }

  void _trimTerminalSnapshotCache() {
    var bytes = 0;
    for (final cached in _terminalSnapshotCache.values) {
      bytes += cached.retainedBytes;
    }
    while (_terminalSnapshotCache.length > _maxTerminalSnapshots ||
        bytes > _terminalSnapshotTotalLimit) {
      bytes -= _terminalSnapshotCache
          .remove(_terminalSnapshotCache.keys.first)!
          .retainedBytes;
    }
  }

  bool get isConnectionUsable;
  Set<String> get runtimeCapabilities;

  /// Attaching and detaching both end a pause on the Host.
  void _forgetOutputPause(String sessionId);

  /// Called at the attach reply: what the Host marks after it still counts.
  void _forgetStaleOutput(String sessionId);

  @override
  bool get supportsTerminalHistoryPages =>
      runtimeCapabilities.contains(mobileTerminalHistoryPageCapability);

  @override
  Future<MobileRawTerminalHistoryPage> readTerminalHistoryPage({
    required String workspaceId,
    required String tabId,
    required String sessionId,
    MobileRawTerminalHistoryPage? previous,
    int limitBytes = MobileRawTerminalHistoryPage.defaultPageBytes,
  }) async {
    if (!supportsTerminalHistoryPages || !isConnectionUsable) {
      throw StateError('Terminal history pages unavailable');
    }
    if (limitBytes < 1 ||
        limitBytes > MobileRawTerminalHistoryPage.maxPageBytes ||
        (previous != null &&
            (previous.workspaceId != workspaceId ||
                previous.tabId != tabId ||
                previous.sessionId != sessionId ||
                !identical(previous.connectionScope, _terminalHistoryScope)))) {
      throw ArgumentError('Invalid terminal history page scope');
    }
    final epoch = _terminalSnapshotEpoch;
    final payload = await requestMap('terminal.historyPage', {
      'workspaceId': workspaceId,
      'tabId': tabId,
      'sessionId': sessionId,
      'limitBytes': limitBytes,
      if (previous != null) 'window': previous.window.toJson(),
      if (previous != null) 'beforeCursor': previous.startCursor,
    });
    if (!isConnectionUsable || epoch != _terminalSnapshotEpoch) {
      throw StateError('Terminal history attachment scope changed');
    }
    return MobileRawTerminalHistoryPage.fromReply(
      payload,
      workspaceId: workspaceId,
      tabId: tabId,
      sessionId: sessionId,
      expectedWindow: previous?.window,
      beforeCursor: previous?.startCursor,
      limitBytes: limitBytes,
      connectionScope: _terminalHistoryScope,
    );
  }

  /// Track bytes already delivered to this transport, without another output
  /// listener. A gap, duplicate or stale event can only cause a rejected
  /// SHA-256 proof, never incorrect reconstruction. Only ordered-attach
  /// Hosts qualify; older prefix-only Hosts retain the snapshot-only path.
  void _rememberTerminalOutput(MobileTerminalOutputEvent event) {
    if (_terminalSnapshotCache.isEmpty ||
        !isConnectionUsable ||
        !runtimeCapabilities.contains(mobileTerminalSnapshotPrefixCapability) ||
        !runtimeCapabilities.contains(mobileTerminalOrderedAttachCapability)) {
      return;
    }
    // The hot output path needs no temporary list of matching entries.
    if (!event.replacesScrollback) {
      var grew = false;
      for (final cached in _terminalSnapshotCache.values) {
        if (cached.sessionId == event.sessionId &&
            cached.appendCandidate(event.data, _terminalSnapshotByteLimit)) {
          grew = true;
        }
      }
      if (grew) _trimTerminalSnapshotCache();
      return;
    }
    final matching = [
      for (final entry in _terminalSnapshotCache.entries)
        if (entry.value.sessionId == event.sessionId) entry.key,
    ];
    for (final tabId in matching) {
      // A replacing resync establishes a new candidate boundary. Missing
      // dimensions or oversize data cannot be offered as a prefix.
      final cols = event.snapshotCols;
      final rows = event.snapshotRows;
      if (cols == null ||
          rows == null ||
          event.data.isEmpty ||
          event.data.length > _terminalSnapshotByteLimit) {
        _terminalSnapshotCache.remove(tabId);
      } else {
        _terminalSnapshotCache[tabId] = _CachedTerminalSnapshot(
          sessionId: event.sessionId,
          cols: cols,
          rows: rows,
          bytes: TerminalSnapshotBytes.copyOf(event.data),
        );
      }
    }
    _trimTerminalSnapshotCache();
  }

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
        _forgetStaleOutput(sessionId);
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
    Map<String, Object?> fields, {
    bool allowCheckpoint = true,
  }) async {
    final supported = runtimeCapabilities.contains(
      mobileTerminalSnapshotPrefixCapability,
    );
    // Capture the exact proof sent by this request; a concurrent attach or
    // eviction must never substitute a different cache entry on readback.
    // Remove during the in-flight attach. Freeze a single immutable proof;
    // intervening old-stream frames cannot modify the bytes it describes.
    final epoch = _terminalSnapshotEpoch;
    final retentionEpoch = _terminalSnapshotRetentionEpoch;
    final cached = supported
        ? _terminalSnapshotCache.remove(tabId)?.freezeCandidate()
        : null;
    final limit = _terminalSnapshotByteLimit;
    final proof = cached == null || cached.bytes.length > limit
        ? null
        : await cached.proof(large: _supportsLargeTerminalSnapshots);
    if (!isConnectionUsable || epoch != _terminalSnapshotEpoch) {
      throw StateError('Terminal attachment scope changed during proof.');
    }
    final canCheckpoint =
        allowCheckpoint &&
        proof == null &&
        !fields.containsKey('cols') &&
        !fields.containsKey('rows') &&
        runtimeCapabilities.contains(mobileTerminalOrderedAttachCapability);
    final requestPortable =
        canCheckpoint &&
        !kIsWeb &&
        runtimeCapabilities.contains(
          mobileTerminalPortableCheckpointCapability,
        );
    final requestLineCheckpoint =
        canCheckpoint &&
        (requestPortable ||
            runtimeCapabilities.contains(
              mobileTerminalLineCheckpointCapability,
            ));
    final (payload, handoff) = await _requestAttachmentAtReply(
      'terminal.attach',
      tabId,
      <String, Object?>{
        ...fields,
        'snapshotPrefix': ?proof,
        if (requestPortable)
          'snapshotMode': 'portablePagedV1'
        else if (requestLineCheckpoint)
          'snapshotMode': 'linePagedV1',
      },
    );
    final rawAttachment = payload.mapValue('attachment');
    final reused = rawAttachment['snapshotReusedBytes'];
    try {
      if (epoch != _terminalSnapshotEpoch && isConnectionUsable) {
        throw StateError('Terminal attachment authentication changed.');
      }
      final session = _sessionWithHandoff(payload, handoff);
      if (rawAttachment['snapshotMode'] == 'portablePagedV1') {
        if (!requestPortable ||
            handoff == null ||
            reused != null ||
            session.tab.id != tabId ||
            session.attachment.created ||
            rawAttachment['delta'] != false) {
          throw const FormatException('Unexpected portable checkpoint');
        }
        final attachment = session.attachment;
        final source = _terminalHistoryScope;
        final history = await MobileTerminalPortableHistory.open(
          rawAttachment.mapValue('portableCheckpoint'),
          cols: attachment.snapshotCols,
          rows: attachment.snapshotRows,
          outputCursor: rawAttachment['outputCursor'],
          deltaBytes: attachment.snapshot.length,
          read: (windowId, before) async {
            if (!isConnectionUsable ||
                !identical(source, _terminalHistoryScope)) {
              throw StateError('Terminal checkpoint connection changed');
            }
            final page = await requestMap('terminal.historyPage', {
              'encoding': 'portableCellsV1',
              'sessionId': attachment.sessionId,
              'workspaceId': session.tab.workspaceId,
              'tabId': tabId,
              'windowId': windowId,
              'beforeRow': before,
            });
            if (!isConnectionUsable ||
                !identical(source, _terminalHistoryScope) ||
                page['sessionId'] != attachment.sessionId ||
                page['workspaceId'] != session.tab.workspaceId ||
                page['tabId'] != tabId) {
              throw StateError('Terminal checkpoint scope changed');
            }
            return page;
          },
        );
        if (!isConnectionUsable || epoch != _terminalSnapshotEpoch) {
          throw StateError('Terminal checkpoint authentication changed');
        }
        return MobileTerminalSession(
          tab: session.tab,
          outputHandoff: handoff,
          attachment: MobileTerminalAttachment(
            sessionId: attachment.sessionId,
            created: false,
            running: attachment.running,
            snapshot: attachment.snapshot,
            snapshotCols: attachment.snapshotCols,
            snapshotRows: attachment.snapshotRows,
            portableHistory: history,
          ),
        );
      }
      if (rawAttachment['snapshotMode'] == 'linePagedV1') {
        if (!requestLineCheckpoint ||
            handoff == null ||
            reused != null ||
            session.tab.id != tabId ||
            session.attachment.created ||
            rawAttachment['delta'] != false) {
          throw const FormatException('Unexpected line checkpoint');
        }
        final attachment = session.attachment;
        final source = _terminalHistoryScope;
        final history = MobileTerminalLineHistory.fromReply(
          rawAttachment.mapValue('lineHistory'),
          snapshot: attachment.snapshot,
          cols: attachment.snapshotCols,
          rows: attachment.snapshotRows,
          read: (window, before) async {
            if (!isConnectionUsable ||
                !identical(source, _terminalHistoryScope)) {
              throw StateError('Terminal history connection changed');
            }
            final page = await requestMap('terminal.historyPage', {
              'encoding': 'isolatedLinesV1',
              'sessionId': attachment.sessionId,
              'tabId': tabId,
              'workspaceId': session.tab.workspaceId,
              'window': window,
              'beforeCursor': before,
            });
            if (!isConnectionUsable ||
                !identical(source, _terminalHistoryScope) ||
                page['sessionId'] != attachment.sessionId ||
                page['tabId'] != tabId ||
                page['workspaceId'] != session.tab.workspaceId) {
              throw StateError('Terminal history scope changed');
            }
            return page;
          },
        );
        // A partial recording must NEVER enter the complete raw-prefix cache.
        return MobileTerminalSession(
          tab: session.tab,
          outputHandoff: handoff,
          attachment: MobileTerminalAttachment(
            sessionId: attachment.sessionId,
            created: false,
            running: attachment.running,
            snapshot: attachment.snapshot,
            snapshotCols: attachment.snapshotCols,
            snapshotRows: attachment.snapshotRows,
            lineHistory: history,
          ),
        );
      }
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
            reused + attachment.snapshot.length > limit) {
          throw const FormatException(
            'Invalid terminal snapshot prefix response.',
          );
        }
        final bytes = cached.bytes.append(attachment.snapshot);
        return _rememberTerminalSnapshot(
          tabId,
          session,
          bytes,
          supported: supported,
          retentionEpoch: retentionEpoch,
          prior: attachment.snapshot.isEmpty ? cached : null,
        );
      }
      return _rememberTerminalSnapshot(
        tabId,
        session,
        session.attachment.snapshot,
        supported: supported,
        retentionEpoch: retentionEpoch,
      );
    } on Object {
      // A malformed acknowledgement cannot be treated as a complete
      // snapshot. A later explicit reattach starts from a full snapshot.
      handoff?.discard();
      if (epoch == _terminalSnapshotEpoch &&
          retentionEpoch == _terminalSnapshotRetentionEpoch) {
        _terminalSnapshotCache.remove(tabId);
      }
      // A rejected portable state must never be treated as a blank terminal.
      // Reattach once without the optional checkpoint; the new ordered
      // snapshot covers output queued during validation of the old reply.
      if (requestPortable &&
          rawAttachment['snapshotMode'] == 'portablePagedV1' &&
          epoch == _terminalSnapshotEpoch &&
          isConnectionUsable) {
        return _attachWithSnapshotPrefix(tabId, fields, allowCheckpoint: false);
      }
      rethrow;
    }
  }

  MobileTerminalSession _rememberTerminalSnapshot(
    String tabId,
    MobileTerminalSession session,
    List<int> snapshot, {
    required bool supported,
    required int retentionEpoch,
    _CachedTerminalSnapshot? prior,
  }) {
    final attachment = session.attachment;
    // Memory pressure is not an authentication change. Finish the active
    // attach, but never resurrect discarded candidates from a late reply.
    if (retentionEpoch != _terminalSnapshotRetentionEpoch) {
      return identical(snapshot, attachment.snapshot)
          ? session
          : _sessionWithSnapshot(session, snapshot);
    }
    final cols = attachment.snapshotCols;
    final rows = attachment.snapshotRows;
    _terminalSnapshotCache.remove(tabId);
    if (!supported ||
        !isConnectionUsable ||
        session.tab.id != tabId ||
        snapshot.isEmpty ||
        snapshot.length > _terminalSnapshotByteLimit ||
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
          bytes: TerminalSnapshotBytes.copyOf(snapshot),
        );
    _terminalSnapshotCache[tabId] = entry;
    _trimTerminalSnapshotCache();
    return _sessionWithSnapshot(session, entry.bytes);
  }

  MobileTerminalSession _sessionWithHandoff(
    Map<String, Object?> payload,
    MobileTerminalAttachmentOutput? handoff,
  ) {
    try {
      final parsed = MobileTerminalSession.fromJson(payload);
      _forgetOutputPause(parsed.attachment.sessionId);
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
  Future<void> probeConnection([
    Duration timeout = const Duration(seconds: 4),
  ]) {
    final pending = _probeAttempt;
    if (pending != null) return pending;
    late final Future<void> attempt;
    attempt =
        request('mobile.status.get', const <String, Object?>{
          'includeNetworkStatus': false,
        }, timeout).then<void>((_) {}).whenComplete(() {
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
    _forgetOutputPause(sessionId);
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
    _forgetOutputPause(sessionId);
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
    _terminalSnapshotCache.removeWhere(
      (_, entry) => entry.sessionId == sessionId,
    );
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

/// Snapshot proofs carried from a closed socket onto its replacement.
class TerminalSnapshotRetention {
  TerminalSnapshotRetention._(this._entries);

  final Map<String, _CachedTerminalSnapshot> _entries;
}

class _CachedTerminalSnapshot {
  _CachedTerminalSnapshot({
    required this.sessionId,
    required this.cols,
    required this.rows,
    required this.bytes,
  });

  final String sessionId;
  final int cols;
  final int rows;
  final TerminalSnapshotBytes bytes;
  final BytesBuilder _suffix = BytesBuilder();
  bool _sealed = false;

  int get retainedBytes => bytes.length + _suffix.length;

  bool appendCandidate(Uint8List data, int maxBytes) {
    if (_sealed || data.isEmpty) return false;
    if (data.length > maxBytes - bytes.length - _suffix.length) {
      // Stop at a contiguous candidate prefix. Never retain an unbounded
      // output queue or append later data after an omitted chunk.
      _sealed = true;
      return false;
    }
    _suffix.add(data);
    return true;
  }

  _CachedTerminalSnapshot freezeCandidate() {
    _sealed = false;
    if (_suffix.isEmpty) return this;
    return _CachedTerminalSnapshot(
      sessionId: sessionId,
      cols: cols,
      rows: rows,
      bytes: bytes.append(_suffix.takeBytes()),
    );
  }

  Future<Map<String, Object?>> proof({bool large = false}) async => {
    'sessionId': sessionId,
    'cols': cols,
    'rows': rows,
    'bytes': bytes.length,
    'sha256': await bytes.digest(),
    if (large) 'largeSnapshotV1': true,
  };
}
