// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of '../alera_management_ui.dart';

extension _PanelDraft on _ManagementAgentPanelState {
  Future<void> _takeFiles(
    Future<List<ManagementAttachment>> Function() choose,
  ) async {
    final id = _sessionId;
    try {
      final files = await choose();
      if (mounted && _sessionId == id) attach(files);
    } catch (error) {
      if (!mounted) return;
      setState(() => _error = managementPickProblem(error));
    }
  }

  bool get _pastesPictures =>
      widget.platform.hasPastedFiles != null &&
      widget.platform.pastedFiles != null &&
      _view['chatVersion'] == 1;

  void _takePictures(Future<List<ManagementAttachment>> Function() choose) =>
      unawaited(_takeFiles(choose));

  List<ManagementAttachment> get _attached => _draftController.attached;

  void _choose(ManagementSuggestion item) => _draftController.choose(item);

  void _setDraft(String id, ManagementDraftMessage message) =>
      _draftController.setDraft(id, message);

  void _quote(String text) => _draftController.quote(text);

  void _startEditing(ManagementMessage message) =>
      _draftController.startEditing(message);

  void _stopEditing() => _draftController.stopEditing();

  Future<void> _fork(ManagementMessage message) => _draftController.fork(
    message,
    (truncated) =>
        managementText(context, '{title} (Fork)', {'title': truncated}),
  );

  void _sendNow(String id, int index) => _draftController.sendNow(id, index);

  bool get _canSubmitDraft => _draftController.canSubmitDraft;

  bool get _canQueueDraft => _draftController.canQueueDraft;

  void _submitDraft() => _draftController.submitDraft();

  void _sendNextQueued(String id) => _draftController.sendNextQueued(id);

  void _resumeQueue(String id) => _draftController.resumeQueue(id);

  void _noticeAnswers(List<ManagementMessage> messages) =>
      _draftController.noticeAnswers(messages, _revealed);

  void _trackTurn() => _draftController.trackTurn();

  KeyEventResult _recallStep(int step) => _draftController.recallStep(step);

  String? _nextMessage(String id) => _draftController.nextMessage(id);

  bool _takeNextMessage(String id) => _draftController.takeNextMessage(id);

  bool get _canSendNow => _draftController.canSendNow;

  /// Stops the running turn. Null when there is nothing to stop.
  VoidCallback? get _cancelTurn {
    final scope = _scope;
    final turn = _turn;
    if ((_phase != 'running' && _phase != 'queued') ||
        _busy ||
        !_fresh ||
        !_canControl ||
        scope == null ||
        turn == null) {
      return null;
    }
    return () => unawaited(
      _run(() async {
        await widget.client.cancel(scope, turn);
      }),
    );
  }

  void _newLine() => _draftController.insertNewLine(edit);

  void _interruptAndSend() => _draftController.interruptAndSend();
}
