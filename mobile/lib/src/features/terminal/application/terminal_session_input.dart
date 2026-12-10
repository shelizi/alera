part of 'terminal_session_controller.dart';

extension TerminalSessionInput on TerminalSessionController {
  /// Raw accessory/direct keys are never pasted or deferred.
  Future<void> write(List<int> bytes) => _inputBatcher.write(bytes);

  /// Explicit paste never submits and brackets only when the text needs it.
  Future<void> pasteText(String text) {
    _inputBatcher.flush();
    return _runAttachedOperation((client, id) {
      final delivery = TerminalComposeDelivery.forText(
        text,
        withEnter: false,
        hostSupportsDeferredInput: client.supportsDeferredTerminalInput,
      );
      return client.writeTerminal(
        id,
        delivery.bytes,
        bracketedPaste: delivery.bracketedPaste,
      );
    });
  }

  /// Explicit compose submissions must be acknowledged by the exact live
  /// attachment. Unlike raw key/resize recovery, never replay a full prompt.
  Future<void> sendComposedText(String text, {required bool withEnter}) {
    _inputBatcher.flush();
    return _writeToObservedAttachment(inputAttachmentRevision, (client, id) {
      final delivery = TerminalComposeDelivery.forText(
        text,
        withEnter: withEnter,
        hostSupportsDeferredInput: client.supportsDeferredTerminalInput,
      );
      return client.writeTerminal(
        id,
        delivery.bytes,
        bracketedPaste: delivery.bracketedPaste,
        deferredEnter: delivery.deferredEnter,
      );
    });
  }

  /// Local proof for a one-shot shortcut chosen while a sheet is open.
  int? get inputAttachmentRevision {
    if (_disposed || _recovering || _initialAttaching || _desktopReclaimed)
      return null;
    final session = state.value;
    if (state is! AsyncData<TerminalTabSession> ||
        session == null ||
        !session.running ||
        session.sessionId != _sessionId)
      return null;
    final current = ref.read(terminalClientProvider(hostId));
    if (current is! AsyncData<MobileTerminalClient> ||
        !identical(current.value, _client))
      return null;
    return _attachmentRevision;
  }

  Future<void> writeShortcut(List<int> bytes, {required int revision}) {
    // Raw keys queued in this microtask must precede the explicit shortcut.
    _inputBatcher.flush();
    return _writeToObservedAttachment(
      revision,
      (client, id) => client.writeTerminal(id, bytes),
    );
  }

  Future<void> _writeToObservedAttachment(
    int? revision,
    Future<void> Function(MobileTerminalClient, String) operation,
  ) async {
    if (revision == null || revision != inputAttachmentRevision) {
      throw StateError('Terminal input attachment is not ready.');
    }
    // Do not await a new attachment before sending. The observed client and
    // session are captured synchronously and an unknown outcome is not retried.
    await operation(_client!, _sessionId!);
  }

  Future<void> resize(int cols, int rows) async {
    if (cols <= 0 || rows <= 0) {
      return;
    }
    _cols = cols;
    _rows = rows;
    await _runAttachedOperation(
      (client, sessionId) => client.resizeTerminal(sessionId, cols, rows),
    );
  }
}
