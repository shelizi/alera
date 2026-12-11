part of 'terminal_runtime.dart';

mixin _TerminalSessionCapabilitiesSupport on TerminalSessionHandle {
  WorkspaceTabRecord get _tab;

  TerminalPtySession? get _ptySession;

  bool get _disposed;

  int _pulseReadRevision = 0;

  void _notifyInteraction(String message, {bool error = false});

  late final ValueNotifier<TerminalPulseState> _terminalPulseNotifier =
      ValueNotifier<TerminalPulseState>(
        TerminalPulseState(configuration: _tab.terminalPulse, armed: false),
      );

  @override
  bool get canRestart {
    final session = _ptySession;
    return session is RecoverableTerminalPtySession && session.supportsRestart;
  }

  @override
  bool get supportsTerminalPulse {
    final session = _ptySession;
    return isRunning &&
        session is TerminalPulsePtySession &&
        session.supportsTerminalPulse;
  }

  @override
  ValueListenable<TerminalPulseState> get terminalPulseState =>
      _terminalPulseNotifier;

  @override
  Future<void> configureTerminalPulse({
    required TerminalPulseConfiguration configuration,
    required bool armed,
  }) async {
    await ensureStarted();
    final session = _ptySession;
    if (session is! TerminalPulsePtySession || !session.supportsTerminalPulse) {
      throw UnsupportedError(
        'The running terminal host does not support Terminal Pulse.',
      );
    }
    // A supplementary startup read must not overwrite an explicit change.
    _pulseReadRevision++;
    final state = await session.configureTerminalPulse(
      configuration: configuration,
      armed: armed,
    );
    if (_disposed || !identical(_ptySession, session)) {
      return;
    }
    _pulseReadRevision++;
    _terminalPulseNotifier.value = isRunning
        ? state
        : TerminalPulseState(configuration: state.configuration, armed: false);
    notifyListeners();
  }

  void _syncTerminalPulseConfiguration(WorkspaceTabRecord tab) {
    final pulse = _terminalPulseNotifier.value;
    if (pulse.configuration == tab.terminalPulse) {
      return;
    }
    _pulseReadRevision++;
    _terminalPulseNotifier.value = TerminalPulseState(
      configuration: tab.terminalPulse,
      armed: pulse.armed,
      statusKnown: pulse.statusKnown,
      error: pulse.error,
    );
  }

  Future<void> _refreshTerminalPulseState(
    TerminalPtySession session, {
    required bool Function() isCurrent,
  }) async {
    final revision = ++_pulseReadRevision;
    bool canApply() => isCurrent() && _pulseReadRevision == revision;
    if (session is! TerminalPulsePtySession || !session.supportsTerminalPulse) {
      if (canApply()) {
        _markTerminalPulseDisarmed();
      }
      return;
    }
    if (!canApply()) {
      return;
    }
    final current = _terminalPulseNotifier.value;
    _terminalPulseNotifier.value = TerminalPulseState(
      configuration: current.configuration,
      armed: current.armed,
      statusKnown: false,
      error: current.error,
    );
    try {
      final state = await session.terminalPulseStatus();
      if (canApply()) {
        _terminalPulseNotifier.value = state;
      }
    } catch (error) {
      if (!canApply()) {
        return;
      }
      final current = _terminalPulseNotifier.value;
      _handleTerminalPulseChanged(
        TerminalPulseState(
          configuration: current.configuration,
          armed: current.armed,
          statusKnown: false,
          error: 'Terminal Pulse status could not be refreshed: $error',
        ),
      );
    }
  }

  void _markTerminalPulseDisarmed() {
    _pulseReadRevision++;
    final current = _terminalPulseNotifier.value;
    if (current.statusKnown &&
        !current.armed &&
        current.configuration == _tab.terminalPulse) {
      return;
    }
    _terminalPulseNotifier.value = TerminalPulseState(
      configuration: _tab.terminalPulse,
      armed: false,
    );
  }

  void _handleTerminalPulseChanged(TerminalPulseState state) {
    _pulseReadRevision++;
    _terminalPulseNotifier.value = state;
    if (state.error case final error?) {
      _notifyInteraction(error, error: true);
    }
    notifyListeners();
  }
}
