part of 'workspace_editor_surface.dart';

extension _WorkspaceEditorReveal on _WorkspaceEditorSurfaceState {
  EditorSelectionView _selectionView() {
    final selection = _controller.selection;
    int? start;
    int? end;
    var text = '';
    if (!_loading && selection.isValid && !selection.isCollapsed) {
      final last = _controller.getLineAtOffset(selection.end);
      // A selection that ends before the first letter of a line leaves it out.
      final ends = _controller.getLineStartOffset(last) == selection.end
          ? last - 1
          : last;
      start = _controller.getLineAtOffset(selection.start) + 1;
      end = math.max(ends + 1, start);
      final all = _controller.text;
      text = all.substring(
        code_forge.CodeForgeController.scalarToUtf16Offset(
          all,
          selection.start,
        ),
        code_forge.CodeForgeController.scalarToUtf16Offset(all, selection.end),
      );
    }
    // The editor has no query for this. Wrapped and folded lines make it
    // approximate.
    int? first;
    int? visible;
    if (!_loading && _verticalScrollController.hasClients) {
      final position = _verticalScrollController.position;
      final height =
          (Theme.of(context).textTheme.bodyMedium?.fontSize ?? 14) * 1.35;
      final lines = _controller.lineCount;
      first = math.min((position.pixels / height).floor() + 1, lines);
      visible = math.min(
        ((position.pixels + position.viewportDimension) / height).ceil(),
        lines,
      );
    }
    return (
      selectionStart: start,
      selectionEnd: end,
      selection: text,
      startOffset: !_loading && selection.isValid ? selection.start : null,
      endOffset: !_loading && selection.isValid ? selection.end : null,
      cursorLine: !_loading && selection.isValid
          ? _controller.getLineAtOffset(selection.start) + 1
          : null,
      visibleStart: first,
      visibleEnd: visible,
    );
  }

  Future<void> _reloadFromDiskAfterExternalChange() async {
    if (_isDirty()) {
      return;
    }
    final scrollPosition = _captureEditorScrollPosition();
    _autosave.cancelPending();
    _document.clearSnapshot();
    await _load(restoreScrollPosition: scrollPosition);
  }

  _WorkspaceEditorScrollPosition _captureEditorScrollPosition() {
    return _WorkspaceEditorScrollPosition(
      verticalOffset: _editorScrollOffset(_verticalScrollController),
      horizontalOffset: _editorScrollOffset(_horizontalScrollController),
    );
  }

  double? _editorScrollOffset(ScrollController controller) {
    return controller.hasClients ? controller.offset : null;
  }

  /// Records where the user is in this tab before the surface goes away, so
  /// switching back restores it instead of starting at the top.
  void _rememberEditorViewState() {
    if (_loading || _loadError != null || widget.tab.filePath == null) {
      return;
    }
    final selection = _controller.selection;
    _document.viewState = EditorViewState(
      verticalOffset: _editorScrollOffset(_verticalScrollController),
      horizontalOffset: _editorScrollOffset(_horizontalScrollController),
      selectionBase: selection.isValid ? selection.baseOffset : null,
      selectionExtent: selection.isValid ? selection.extentOffset : null,
    );
  }

  /// The remembered position for this tab, unless a pending reveal (Go to
  /// Definition, search result) asked to land somewhere specific.
  _WorkspaceEditorScrollPosition? _rememberedEditorScrollPosition() {
    final view = _document.viewState;
    if (view == null || _document.pendingReveal != null) {
      return null;
    }
    return _WorkspaceEditorScrollPosition(
      verticalOffset: view.verticalOffset,
      horizontalOffset: view.horizontalOffset,
      selectionBase: view.selectionBase,
      selectionExtent: view.selectionExtent,
    );
  }

  void _scheduleEditorScrollRestore(
    _WorkspaceEditorScrollPosition scrollPosition, {
    required int requestId,
    int attempt = 0,
  }) {
    SchedulerBinding.instance.addPostFrameCallback((_) {
      if (!mounted ||
          requestId != _loadRequestId ||
          _loading ||
          _loadError != null) {
        return;
      }
      if (attempt == 0) {
        _restoreEditorSelection(scrollPosition);
      }
      final verticalDone = _restoreEditorScrollOffset(
        _verticalScrollController,
        scrollPosition.verticalOffset,
      );
      final horizontalDone = _restoreEditorScrollOffset(
        _horizontalScrollController,
        scrollPosition.horizontalOffset,
      );
      // The editor can take several frames to lay out a long document; until
      // then the extent is too short and the offset would be clamped short.
      if ((!verticalDone || !horizontalDone) &&
          attempt < _workspaceEditorScrollRestoreAttempts) {
        _scheduleEditorScrollRestore(
          scrollPosition,
          requestId: requestId,
          attempt: attempt + 1,
        );
        SchedulerBinding.instance.scheduleFrame();
      }
    });
  }

  void _restoreEditorSelection(_WorkspaceEditorScrollPosition position) {
    final base = position.selectionBase;
    final extent = position.selectionExtent;
    if (base == null || extent == null) {
      return;
    }
    final length = _controller.length;
    _controller.selection = TextSelection(
      baseOffset: base.clamp(0, length).toInt(),
      extentOffset: extent.clamp(0, length).toInt(),
    );
  }

  /// Returns whether [offset] was reached (or nothing is left to restore).
  bool _restoreEditorScrollOffset(ScrollController controller, double? offset) {
    if (offset == null) {
      return true;
    }
    if (!controller.hasClients) {
      return false;
    }
    final position = controller.position;
    final target = offset
        .clamp(position.minScrollExtent, position.maxScrollExtent)
        .toDouble();
    if (position.pixels != target) {
      controller.jumpTo(target);
    }
    return target == offset;
  }

  void _revealOrDefer(WorkspaceEditorRevealTarget target) {
    if (_loading || _loadError != null) {
      _document.pendingReveal = target;
      return;
    }
    _reveal(target);
  }

  void _applyPendingReveal() {
    final target = _editorSessions.takePendingReveal(widget.tab.id);
    if (target != null) {
      _revealOrDefer(target);
    }
  }

  void _reveal(WorkspaceEditorRevealTarget target) {
    if (!mounted || _controller.lineCount == 0) {
      _editorSessions.completeReveal(widget.tab.id, target, applied: false);
      return;
    }
    final revealSequence = ++_revealSequence;
    final tabId = widget.tab.id;
    final lineIndex = (target.line - 1)
        .clamp(0, _controller.lineCount - 1)
        .toInt();
    final lineText = _controller.getLineText(lineIndex);
    final displayRange = workspaceEditorDisplayRevealRange(
      rawText: _document.loadedRawText,
      lineNumber: target.line,
      rawColumn: target.column,
      rawMatchLength: target.matchLength,
      tabSize: _currentEditorTabSize(),
    );
    final columnIndex = displayRange.columnIndex.clamp(0, lineText.length);
    final startOffset = _controller.getLineStartOffset(lineIndex) + columnIndex;
    final endOffset = (startOffset + displayRange.matchLength)
        .clamp(startOffset, _controller.length)
        .toInt();
    _controller.selection = TextSelection(
      baseOffset: startOffset,
      extentOffset: endOffset,
    );
    _scheduleEditorRevealScroll(
      target,
      lineIndex,
      tabId: tabId,
      sequence: revealSequence,
    );
  }

  void _scheduleEditorRevealScroll(
    WorkspaceEditorRevealTarget target,
    int lineIndex, {
    required String tabId,
    required int sequence,
    int attempt = 0,
  }) {
    SchedulerBinding.instance.addPostFrameCallback((_) {
      if (!mounted || widget.tab.id != tabId || sequence != _revealSequence) {
        _editorSessions.completeReveal(tabId, target, applied: false);
        return;
      }
      try {
        _controller.scrollToLine(lineIndex);
        _focusNode.requestFocus();
        _editorSessions.completeReveal(tabId, target, applied: true);
      } on StateError {
        if (attempt >= _workspaceEditorScrollRestoreAttempts) {
          _editorSessions.completeReveal(tabId, target, applied: false);
          return;
        }
        // A newly mounted/native-loaded editor can need another layout frame
        // before the viewport accepts scrollToLine. Never acknowledge early.
        _scheduleEditorRevealScroll(
          target,
          lineIndex,
          tabId: tabId,
          sequence: sequence,
          attempt: attempt + 1,
        );
        SchedulerBinding.instance.scheduleFrame();
      }
    });
  }
}

/// About half a second at 60 Hz: enough for a large native document to lay
/// out, short enough that a document that shrank does not keep retrying.
const int _workspaceEditorScrollRestoreAttempts = 30;

class const _WorkspaceEditorScrollPosition({
  final double? verticalOffset,
  final double? horizontalOffset,
  final int? selectionBase,
  final int? selectionExtent,
});

@visibleForTesting
WorkspaceEditorDisplayRevealRange workspaceEditorDisplayRevealRange({
  required String? rawText,
  required int lineNumber,
  required int rawColumn,
  required int rawMatchLength,
  required int tabSize,
}) {
  final rawLine = _rawLineAt(rawText, lineNumber);
  if (rawLine == null) {
    return WorkspaceEditorDisplayRevealRange(
      columnIndex: (rawColumn - 1).clamp(0, rawColumn).toInt(),
      matchLength: rawMatchLength,
    );
  }
  final startOffset = _displayUtf16OffsetForRawColumn(
    rawLine: rawLine,
    rawColumn: rawColumn,
    tabSize: tabSize,
  );
  final endOffset = _displayUtf16OffsetForRawColumn(
    rawLine: rawLine,
    rawColumn: rawColumn + rawMatchLength,
    tabSize: tabSize,
  );
  return WorkspaceEditorDisplayRevealRange(
    columnIndex: startOffset,
    matchLength: (endOffset - startOffset).clamp(0, endOffset).toInt(),
  );
}

@visibleForTesting
class const WorkspaceEditorDisplayRevealRange({
  required final int columnIndex,
  required final int matchLength,
});

String? _rawLineAt(String? rawText, int lineNumber) {
  if (rawText == null || lineNumber < 1) {
    return null;
  }
  var currentLine = 1;
  var start = 0;
  for (var index = 0; index <= rawText.length; index += 1) {
    if (index < rawText.length && rawText.codeUnitAt(index) != 0x0A) {
      continue;
    }
    if (currentLine == lineNumber) {
      var end = index;
      if (end > start && rawText.codeUnitAt(end - 1) == 0x0D) {
        end -= 1;
      }
      return rawText.substring(start, end);
    }
    currentLine += 1;
    start = index + 1;
  }
  return null;
}

int _displayUtf16OffsetForRawColumn({
  required String rawLine,
  required int rawColumn,
  required int tabSize,
}) {
  final effectiveTabSize = tabSize.clamp(1, 8).toInt();
  final rawLength = rawLine.runes.length;
  final rawIndexLimit = (rawColumn - 1).clamp(0, rawLength).toInt();
  var rawIndex = 0;
  var visualColumn = 0;
  var utf16Offset = 0;
  for (final rune in rawLine.runes) {
    if (rawIndex >= rawIndexLimit) {
      break;
    }
    rawIndex += 1;
    if (rune == 0x09) {
      final spaces = effectiveTabSize - (visualColumn % effectiveTabSize);
      visualColumn += spaces;
      utf16Offset += spaces;
    } else {
      visualColumn += 1;
      utf16Offset += String.fromCharCode(rune).length;
    }
  }
  return utf16Offset;
}

@visibleForTesting
bool workspaceEditorIsUnsupportedFileError(Object error) {
  if (error is native.WorkspaceFileError) {
    return error.kind == native.WorkspaceFileErrorKind.unsupported;
  }
  // CodeForge's native workspace source reports unsupported binary/size
  // errors as strings rather than WorkspaceFileError. Distinguish these from
  // missing files, permission failures and other actionable load failures.
  final description = error.toString().toLowerCase();
  return description.contains('binary-looking text content') ||
      description.contains('unsupported text file size') ||
      description.contains('unsupported detected text encoding') ||
      description.contains('unsupported legacy text encoding');
}

class const WorkspaceEditorUnsupportedFileView({
  super.key,
  required this.onOpenWithDefaultApplication,
}) extends StatelessWidget {
  final VoidCallback onOpenWithDefaultApplication;

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Text(
            context.tr('This file type is not supported by the editor.'),
            style: Theme.of(context).textTheme.bodyMedium
                ?.copyWith(color: AleraTokens.foregroundMuted),
          ),
          const SizedBox(height: AleraTokens.space12),
          FilledButton.icon(
            onPressed: onOpenWithDefaultApplication,
            icon: const Icon(AleraIcons.external, size: 16),
            label: Text(context.tr('Open with Default Application')),
          ),
        ],
      ),
    );
  }
}

class const _EditorMessage({required final String message})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Center(
      child: Text(
        message,
        style: Theme.of(context).textTheme.bodyMedium
            ?.copyWith(color: AleraTokens.foregroundMuted),
      ),
    );
  }
}
