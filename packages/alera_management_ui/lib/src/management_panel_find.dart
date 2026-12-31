// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of '../alera_management_ui.dart';

extension _PanelFind on _ManagementAgentPanelState {
  /// Text fields let go of the focus when something beside them is clicked.
  void _keepChatFocus() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && !_chatFocus.hasFocus) _chatFocus.requestFocus();
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  void _openFind() {
    setState(() => _finding = true);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _findFocus.requestFocus();
      _find.selection = TextSelection(
        baseOffset: 0,
        extentOffset: _find.text.length,
      );
    });
    unawaited(_findEarlier());
  }

  void _closeFind() {
    setState(() {
      _finding = false;
      _found = null;
    });
    if (!_touch) _draftFocus.requestFocus();
  }

  void _stepFind(int step) {
    final matches = managementFindMatches(
      _cache?.messages ?? const [],
      _find.text,
    );
    if (matches.isEmpty) return;
    final at = matches.indexOf(_found ?? '');
    setState(() => _found = matches[(at + step) % matches.length]);
    _showMessage(_found!);
  }

  /// A search covers the whole chat, so earlier pages are read for it.
  Future<void> _findEarlier() async {
    if (_findingEarlier) return;
    _findingEarlier = true;
    try {
      while (mounted &&
          _finding &&
          _canRead &&
          _find.text.trim().isNotEmpty &&
          _cache?.hasOlder == true &&
          !_cache!.localLimit) {
        final before = _cache!.beforeSequence;
        await _loadOlder();
        if (!mounted || !_finding) return;
        if (_found == null) _findChanged();
        // Busy with something else, or the connection is gone for a moment.
        if (_cache?.beforeSequence == before) {
          await Future<void>.delayed(const Duration(milliseconds: 400));
        }
      }
    } finally {
      _findingEarlier = false;
      if (mounted) setState(() {});
    }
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
