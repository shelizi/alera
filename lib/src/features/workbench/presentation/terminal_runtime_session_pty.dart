part of 'terminal_runtime.dart';

/// PTY lifecycle, creation, generation filtering, and teardown for a
/// session handle.
extension _XtermTerminalSessionPty on _XtermTerminalSessionHandle {
  Future<bool> _startPtySession() async {
    final launches = _launchInputOwner.candidateLaunches();
    if (launches.isEmpty) {
      throw StateError(_noTerminalShellCandidatesMessage());
    }
    // A tab's display workspace may change while its PTY/session identity
    // stays intact. If a process later needs to be re-minted (explicit
    // restart or host recovery), preserve the original launch directory and
    // hook environment rather than silently running Claude/Codex against
    // the destination repository.
    final executionWorkspace = _tab.payload['terminalExecutionWorkspaceId'];
    final executionDirectory =
        _tab.payload['terminalExecutionWorkingDirectory'];
    final launchWorkspaceId =
        executionWorkspace is String && executionWorkspace.trim().isNotEmpty
        ? executionWorkspace
        : _workspace.id;
    final launchDirectory =
        executionDirectory is String && executionDirectory.trim().isNotEmpty
        ? executionDirectory
        : _workspace.path;
    final agentHookEnvironment = await _launchInputOwner
        .buildAgentHookEnvironment(
          terminalSessionId: _tab.terminalSessionId,
          workspaceId: launchWorkspaceId,
          tabId: _tab.id,
        );
    Object? lastError;
    for (final launch in launches) {
      final session = _ptySessionFactory.create(
        sessionId: _tab.terminalSessionId,
        workspaceId: _workspace.id,
        tabId: _tab.id,
      );
      if (session is WorkspaceAwareTerminalPtySession) {
        final receipt = _tab.payload['lastTerminalTabTransfer'];
        session.updateDisplayTransferMutationId(
          receipt is Map && receipt['id'] is String
              ? receipt['id'] as String
              : null,
        );
      }
      final generation = ++_ptyGeneration;
      final sub = session.events.listen(
        (event) => _handlePtySessionEvent(event, generation),
      );
      _activePtyGeneration = generation;
      try {
        final prepared = await _launchInputOwner.prepareLaunch(
          launch: launch,
          workspacePath: launchDirectory,
          resolvedLoginShell: _settings.resolvedLoginShell,
          agentHookEnvironment: agentHookEnvironment,
        );
        await session.start(
          launch: prepared.workspaceLaunch,
          workingDirectory: withoutWindowsPathPrefix(launchDirectory),
          cols: _requestedCols,
          rows: _requestedRows,
          onProcessCreated: () => _launchInputOwner.onProcessCreated(
            terminalSessionId: _tab.terminalSessionId,
            session: session,
            workspaceLaunch: prepared.workspaceLaunch,
            interactiveShell: prepared.interactiveShell,
            initialCommand: _canonicalClaudeStartupCommand(
              initialCommand: _tab.initialCommand,
              agentType: _tab.payload['agentType'],
              settingsEnabled: _settings.showCodeBlockCopyButton,
              environment: prepared.workspaceLaunch.environment,
              interactiveShell: prepared.interactiveShell,
            ),
            isCurrent: () => !_disposed && _activePtyGeneration == generation,
          ),
        );
        if (_disposed || _activePtyGeneration != generation) {
          unawaited(sub.cancel());
          session.dispose();
          _prunePtyGenerationState();
          return false;
        }
        _ptySession = session;
        _ptyOutputPaused = false;
        _ptySessionSub = sub;
        // start() already completed. Deliver queued keystrokes before the
        // first await after publishing the session, otherwise a key arriving
        // during the Pulse status request overtakes the buffered first key.
        if (!_exitedPtyGenerations.contains(generation)) {
          _flushPendingTerminalInput();
        }
        bool isCurrent() =>
            !_disposed &&
            _activePtyGeneration == generation &&
            identical(_ptySession, session);
        if (!isCurrent()) {
          unawaited(sub.cancel());
          session.dispose();
          _prunePtyGenerationState();
          return false;
        }
        if (!_outputVisible) {
          _syncPtyOutputVisibility();
        }
        _flushPendingPtyResize();
        _running = !_exitedPtyGenerations.contains(generation);
        _prunePtyGenerationState();
        _notifySessionListeners();
        // Pulse is supplementary Host state, not part of PTY readiness.
        // Preserve the first-input ordering above and release the startup
        // overlay even if this independent status RPC is delayed.
        bool pulseIsCurrent() =>
            isCurrent() &&
            _running &&
            !_exitedPtyGenerations.contains(generation);
        if (pulseIsCurrent()) {
          unawaited(
            _refreshTerminalPulseState(session, isCurrent: pulseIsCurrent),
          );
        }
        return !_disposed &&
            _activePtyGeneration == generation &&
            identical(_ptySession, session);
      } catch (error) {
        if (_disposed || _activePtyGeneration != generation) {
          unawaited(sub.cancel());
          session.dispose();
          _prunePtyGenerationState();
          return false;
        }
        lastError = error;
        _suppressedExitPtyGenerations.add(generation);
        if (_activePtyGeneration == generation) {
          _activePtyGeneration = null;
        }
        if (identical(_ptySession, session)) {
          _ptySession = null;
          _ptyOutputPaused = false;
        }
        if (identical(_ptySessionSub, sub)) {
          _ptySessionSub = null;
        }
        unawaited(sub.cancel());
        session.dispose();
        _prunePtyGenerationState();
      }
    }
    throw StateError('No desktop PTY shell could be started: $lastError');
  }

  void _handlePtySessionEvent(TerminalPtySessionEvent event, int generation) {
    if (_disposed || generation != _activePtyGeneration) {
      return;
    }
    switch (event) {
      // Output that arrives while hidden is queued, not dropped. The host
      // counts a frame as delivered the moment the client's queue takes it, so
      // discarding between losing visibility and the pause taking effect would
      // leave a gap that no later resume knows to resend.
      case TerminalPtyOutputEvent(:final data):
        _ptyOutputController.add(data);
      case TerminalPtyOutputTextEvent(:final text):
        // Already decoded by the reader isolate, so it skips the local
        // decoder entirely.
        _handleTerminalOutput(text);
      case TerminalPtySnapshotEvent(:final data, :final resetInteractionModes):
        _pendingInteractionModeReset |= resetInteractionModes;
        if (_outputVisible) {
          final shouldResetInteractionModes = _pendingInteractionModeReset;
          _preparePointerInputForSnapshot();
          final directHydration = _replaceTerminalWithSnapshot(
            data,
            resetInteractionModes: shouldResetInteractionModes,
          );
          if (!directHydration) {
            _completePointerInputSnapshotCatchUp();
          }
          _pendingInteractionModeReset = false;
        }
      case TerminalPtySnapshotTextEvent(
        :final text,
        :final resetInteractionModes,
      ):
        _pendingInteractionModeReset |= resetInteractionModes;
        if (_outputVisible) {
          final shouldResetInteractionModes = _pendingInteractionModeReset;
          _preparePointerInputForSnapshot();
          final directHydration = _replaceTerminalWithSnapshotText(
            text,
            resetInteractionModes: shouldResetInteractionModes,
          );
          if (!directHydration) {
            _completePointerInputSnapshotCatchUp();
          }
          _pendingInteractionModeReset = false;
        }
      case TerminalPtyExitEvent(:final exitCode):
        _handlePtyExit(
          exitCode: exitCode,
          generation: generation,
          notifyRuntime: event.notifyRuntime,
        );
      case TerminalPtyErrorEvent(:final error):
        _setTerminalHostError(error);
      case TerminalPtyPulseChangedEvent(:final state):
        _handleTerminalPulseChanged(state);
    }
  }

  void _handlePtyExit({
    required int exitCode,
    required int generation,
    required bool notifyRuntime,
  }) {
    if (!_exitedPtyGenerations.add(generation)) {
      return;
    }
    _running = false;
    _markTerminalPulseDisarmed();
    // An exit ends the usefulness of the restore overlay immediately. The
    // remaining restore bytes may still drain through the frame-budgeted
    // pipeline below, but they must not leave a stale "restoring" surface over
    // an already-exited terminal.
    _finishRestore();
    // Keep process-exit delivery on the same frame-budgeted pipeline as live
    // output. A process can exit immediately after a burst, and synchronously
    // parsing the entire pending backlog here would block the Flutter UI isolate.
    _queueTerminalOutput(terminalInteractionModeReset);
    _queueTerminalOutput('\n[process exited: $exitCode]\n');
    _flushPendingTerminalOutputFrame(force: true);
    _notifySessionListeners();
    if (notifyRuntime && !_suppressedExitPtyGenerations.contains(generation)) {
      _onExit(
        TerminalRuntimeExitEvent(
          workspaceId: workspaceId,
          tabId: tabId,
          exitCode: exitCode,
          autoCloseOnSuccess: _tab.autoCloseOnSuccess,
        ),
      );
    }
    unawaited(_stopPtySessionWithMode(suppressExit: true, terminate: false));
  }

  Future<void> _stopPtySession({required bool suppressExit}) async {
    await _stopPtySessionWithMode(suppressExit: suppressExit, terminate: true);
  }

  Future<void> _performStopPtySessionWithMode({
    required bool suppressExit,
    required bool terminate,
  }) async {
    _pendingPtyResizeTimer?.cancel();
    _pendingPtyResizeTimer = null;
    _pendingPtySize = null;
    _pendingParserWorkerSize = null;
    _selectionCopyTimer?.cancel();
    _selectionCopyTimer = null;
    _launchInputOwner.cancelDeferredSubmitEnter(this);
    final generation = _activePtyGeneration;
    if (suppressExit && generation != null) {
      _suppressedExitPtyGenerations.add(generation);
    }
    if (_activePtyGeneration == generation) {
      _activePtyGeneration = null;
    }
    final sub = _ptySessionSub;
    _ptySessionSub = null;
    await sub?.cancel();
    final session = _ptySession;
    _ptySession = null;
    _ptyOutputPaused = false;
    _pendingTerminalInput.clear();
    _pendingTerminalInputLength = 0;
    if (terminate) {
      session?.terminate();
    } else {
      session?.dispose();
    }
    _prunePtyGenerationState();
  }

  void _prunePtyGenerationState() {
    final active = _activePtyGeneration;
    _exitedPtyGenerations.removeWhere((generation) => generation != active);
    _suppressedExitPtyGenerations.removeWhere(
      (generation) => generation != active,
    );
  }
}
