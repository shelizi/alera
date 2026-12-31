part of '../alera_management_ui.dart';

extension _PanelFind on _ManagementAgentPanelState {
  /// Text fields let go of the focus when something beside them is clicked.
  void _keepChatFocus() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && !_chatFocus.hasFocus) _chatFocus.requestFocus();
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  /// Goes to the request that the editor's prompt box asked to see.
  void _showWanted(String? id) {
    if (id == null) return;
    final source = widget.platform.editorContext;
    final wanted = source?.wanted(id);
    if (wanted == null) return;
    final message = _cache?.messages
        .where(
          (message) =>
              message.kind == 'user' &&
              message.text.contains('alera-edit:$wanted'),
        )
        .lastOrNull;
    if (message == null) return;
    source!.shown();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _sessionId == id) _showMessage(message.key!);
    });
  }

  /// Unfolds and scrolls to one message of the loaded history.
  void _showMessage(String key) {
    final id = _sessionId;
    final messages = _cache?.messages;
    if (id == null || messages == null) return;
    final index = messages.indexWhere((message) => message.key == key);
    if (index < 0) return;
    if (messages[index].kind == 'thought') _remember(_openThoughts, key);
    for (final row in managementTranscriptRows(
      messages,
      live: _working && _fresh,
    )) {
      if ((row.kind == ManagementRowKind.turn ||
              row.kind == ManagementRowKind.routine ||
              row.kind == ManagementRowKind.routines) &&
          row.start <= index &&
          index < row.end) {
        _remember(_openTurns, row.key);
      }
      // A thought between two calls is one of the steps behind their line.
      if (row.kind == ManagementRowKind.tools &&
          row.covers(index) &&
          messages[index].kind == 'thought') {
        _remember(_expandedToolGroups, 'tool-$id-${row.key}');
      }
    }
    setState(() {});
    _place.show(
      () => mounted && _sessionId == id
          ? _rows.indexWhere((row) => row.covers(index))
          : -1,
    );
  }
}
