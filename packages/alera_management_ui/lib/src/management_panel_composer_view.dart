// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of '../alera_management_ui.dart';

extension _PanelComposerView on _ManagementAgentPanelState {
  Widget _composer(Widget composer) =>
      widget.composerBuilder?.call(context, this, composer) ?? composer;

  bool get _canChangeAgent => canChangeManagementAgent(
    fresh: _fresh,
    canControl: _canControl,
    busy: _busy,
    hasPendingCreate: _memory.pendingCreate != null,
    single: _single,
    turn: _turn,
  );

  void Function(ManagementAgentOption, String)? _setOption(bool archived) =>
      buildManagementOptionSetter(
        scope: _scope,
        fresh: _fresh,
        canControl: _canControl,
        busy: _busy,
        configPending: _configPending,
        archived: archived,
        phase: _phase,
        isStillReady: () {
          final scope = _scope;
          return scope != null &&
              _fresh &&
              _canControl &&
              !_busy &&
              !_configPending &&
              _phase == 'ready' &&
              _sessionId == scope.sessionId &&
              _generation == scope.generation;
        },
        run: _run,
        client: () => widget.client,
      );

  Future<void> _openPicker(BuildContext anchor, bool archived) =>
      showManagementAgentPicker(
        context: context,
        anchor: anchor,
        archived: archived,
        sessionId: _sessionId,
        pickerChanges: _pickerChanges,
        agentsLoaded: () => _agentsLoaded,
        providers: () => _providers,
        record: () => _record,
        status: () => _status,
        currentSessionId: () => _sessionId,
        mobile: _mobile,
        single: _single,
        touch: _touch,
        canControl: _canControl,
        canChangeAgent: () => _canChangeAgent,
        optionSetter: _setOption,
        unavailable: () => _modelUnavailable,
        agentIcon: widget.platform.agentIcon,
        setOpen: (open) {
          if (open) {
            setState(() {
              _pickerOpen = true;
              _agentsLoaded = false;
            });
          } else {
            _pickerOpen = false;
          }
        },
        loadAgents: _loadAgents,
        onSelectAgent: (agent, _) => unawaited(
          _run(() => _single ? _changeAgent(agent) : _create(provider: agent)),
        ),
      );

  String get _modelUnavailable => managementModelUnavailableLabel(
    context,
    active: _active,
    fresh: _fresh,
    phase: _phase,
  );

  /// Attachments and permissions at the left, who answers at the right.
  Widget _composerFooter(ManagementScope? scope, bool archived) =>
      buildManagementComposerFooter(
        context,
        status: _status,
        view: _view,
        provider: _record?['provider'],
        archived: archived,
        touch: _touch,
        canControl: _canControl,
        hasPickFiles: widget.platform.pickFiles != null,
        onPickFiles: widget.platform.pickFiles == null
            ? null
            : () => unawaited(_takeFiles(widget.platform.pickFiles!)),
        setOption: _setOption(archived),
        project: _memory.project(_sessionId ?? ''),
        onRemoveProject: () =>
            setState(() => _memory.saveProject(_sessionId!, null)),
        agentIcon: widget.platform.agentIcon,
        modelUnavailable: _modelUnavailable,
        onOpenPicker: (anchor) => _openPicker(anchor, archived),
        primaryAction: _primaryAction(scope),
      );

  Widget _draftField(String id, bool archived) => buildManagementDraftField(
    sessionId: id,
    draft: _draft,
    draftFocus: _draftFocus,
    touch: _touch,
    single: _single,
    archived: archived,
    enabled:
        !archived && (!_mobile || widget.mobileAccess!['canControl'] == true),
    chatV1: _view['chatVersion'] == 1,
    hasFindFiles: widget.platform.findFiles != null,
    phase: _phase,
    editing: _editing != null,
    busy: _busy,
    hasProject: _memory.project(id) != null,
    suggestions: _suggestions,
    onNewLine: _newLine,
    onInterruptAndSend: _interruptAndSend,
    onChooseSuggestion: _choose,
    onStopEditing: _stopEditing,
    onClearProject: () => setState(() => _memory.saveProject(id, null)),
    cancelTurn: _cancelTurn,
    takeNextMessage: () => _takeNextMessage(id),
    recallStep: _recallStep,
    onSubmitDraft: _submitDraft,
    nextMessage: () => _nextMessage(id),
    pastedFiles: widget.platform.pastedFiles,
    hasPastedFiles: widget.platform.hasPastedFiles,
    pastesPictures: _pastesPictures,
    onAttach: attach,
    onTakePictures: _takePictures,
  );

  /// One round button: Send, or Stop while a turn runs and nothing is written.
  Widget _primaryAction(ManagementScope? scope) => buildManagementPrimaryAction(
    draft: _draft,
    hasAttachments: _attached.isNotEmpty,
    phase: _phase,
    working: _working,
    touch: _touch,
    editing: _editing != null,
    canSubmitDraft: _canSubmitDraft,
    canQueueDraft: _canQueueDraft,
    cancelTurn: _cancelTurn,
    onSubmitDraft: _submitDraft,
  );
}
