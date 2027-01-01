part of 'workspace_editor_surface.dart';

/// Kept beside the editors, so a request goes on while its box is closed.
final _assistRunners = Expando<Map<String, EditorAssistRunner>>();

extension _WorkspaceEditorAssist on _WorkspaceEditorSurfaceState {
  /// [fromKey] only opens the box while the editor itself has the keyboard and
  /// no input method composes.
  void _openEditorAssist({bool fromKey = false}) {
    if (_loading || _loadError != null || widget.tab.filePath == null) return;
    if (fromKey && (!_focusNode.hasFocus || _controller.isComposingActive)) {
      return;
    }
    final selection = _controller.selection;
    if (_assist?.tabId != widget.tab.id) {
      _rebuildForAssist(
        () => _assist = _EditorAssistOpen(
          tabId: widget.tab.id,
          start: selection.isValid ? selection.start : 0,
          end: selection.isValid ? selection.end : 0,
        ),
      );
    }
    // After the frame: the box has to be there, and a menu that opened it has
    // given the editor its focus back by then.
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (mounted && _assist != null) _assistFocus.requestFocus();
      })
      ..ensureVisualUpdate();
  }

  /// The editor's own offset, in code points, of a UTF-16 one.
  int _editorOffset(String text, int offset) =>
      code_forge.CodeForgeController.utf16ToScalarOffset(text, offset);

  void _showProposal(
    EditorEditTarget target,
    ManagementEditProposal? proposal,
  ) {
    final runner = _assistRunner();
    final editId = _editorSessions.editTargets.entries
        .where((entry) => identical(entry.value, target))
        .firstOrNull
        ?.key;
    final review = proposal == null
        ? null
        : runner.reviews[editId] ??
              ManagementEditReview.of(
                target.text,
                target.start,
                target.end,
                proposal,
              );
    // An answer that changes nothing has nothing to review.
    final nothing = review != null && review.isEmpty;
    _rebuildForAssist(
      () => _assist = _EditorAssistOpen(
        tabId: widget.tab.id,
        start: _editorOffset(target.text, target.start),
        end: _editorOffset(target.text, target.end),
        target: target,
        editId: editId,
        proposal: nothing ? null : proposal,
        review: nothing ? null : review,
      ),
    );
    _drawAssistDifference();
    _showCurrentChange();
  }

  void _closeEditorAssist() {
    _rebuildForAssist(() => _assist = null);
    _drawAssistDifference();
    _focusNode.requestFocus();
  }

  /// A change belongs to one file of one tab and is shown nowhere else.
  bool _isHere(EditorEditTarget target) =>
      target.tabId == widget.tab.id && target.path == widget.tab.filePath;

  /// The line of each waiting change, null where it cannot be told.
  List<int?> _changeLines() {
    final open = _assist;
    final (target, review) = (open?.target, open?.review);
    if (target == null || review == null) return const [];
    return _isHere(target)
        ? review.places(_controller.text)
        : List.filled(review.hunks.length, null);
  }

  /// Marks the lines that would go and shows the new ones after them, without
  /// touching the text.
  void _drawAssistDifference() {
    final review = _assist?.review;
    if (review == null) {
      if (_assistDrawn != null) {
        _assistDrawn = null;
        _controller.clearGitDiffDecorations();
      }
      return;
    }
    // Set first: the editor tells of its new marks as of any change.
    _assistDrawn = _controller.text;
    final placed = [
      for (final (index, line) in _changeLines().indexed)
        if (line != null) (line, review.hunks[index]),
    ];
    _controller.setGitDiffDecorations(
      addedRanges: [
        for (final (line, hunk) in placed)
          if (hunk.removed.isNotEmpty) (line, line + hunk.removed.length - 1),
      ],
      removedRanges: [
        for (final (line, hunk) in placed)
          if (hunk.added.isNotEmpty)
            (
              afterLine: line + hunk.removed.length - 1,
              content: hunk.added
                  .map((added) => added.replaceAll('\r', ''))
                  .join('\n'),
            ),
      ],
      // The editor calls its virtual rows removed. Here they are the new ones.
      addedColor: AleraTokens.error,
      removedColor: AleraTokens.success,
    );
  }

  void _redrawAssistAfterChange() {
    // The box follows the lines it is next to.
    if (_assist != null) {
      scheduleMicrotask(() {
        if (mounted) _assistEdits.value++;
      });
    }
    if (_assist?.review == null || _assistDrawn == _controller.text) return;
    scheduleMicrotask(() {
      if (!mounted) return;
      _drawAssistDifference();
      _rebuildForAssist(() {});
    });
  }

  /// The UTF-16 offset at which [line] of [text] begins.
  int _lineOffset(String text, int line) {
    var at = 0;
    for (var i = 0; i < line; i++) {
      final next = text.indexOf('\n', at);
      if (next < 0) return text.length;
      at = next + 1;
    }
    return at;
  }

  void _showCurrentChange() {
    final open = _assist;
    if (open == null || open.review == null) return;
    final lines = _changeLines();
    if (open.index >= lines.length) return;
    if (lines[open.index] case final line?) {
      _controller.scrollToLine(math.max(0, line));
    }
  }

  void _stepChange(int by) {
    final open = _assist;
    final count = open?.review?.hunks.length ?? 0;
    if (open == null || count == 0) return;
    _rebuildForAssist(() => open.index = (open.index + by) % count);
    _showCurrentChange();
  }

  /// One step to undo, and nothing is saved.
  void _replaceText(String after) {
    final text = _controller.text;
    final splice = managementEditSplice(text, after);
    _controller.replaceRange(
      _editorOffset(text, splice.start),
      _editorOffset(text, splice.end),
      splice.inserted,
    );
  }

  /// Keeps what still waits, and ends the review when nothing does.
  void _keepReview(ManagementEditReview rest, {bool accepted = false}) {
    final open = _assist;
    if (open == null) return;
    final runner = _assistRunner();
    if (open.editId case final id?) {
      runner.reviews[id] = rest;
      if (rest.isEmpty) runner.discarded.add(id);
    }
    _assistDrawn = null;
    _controller.clearGitDiffDecorations();
    if (rest.isEmpty) {
      if (accepted && runner.waiting.isEmpty && !runner.busy) {
        _closeEditorAssist();
      } else {
        _rebuildForAssist(() {
          open
            ..review = null
            ..proposal = null;
        });
      }
      return;
    }
    _rebuildForAssist(() {
      open
        ..review = rest
        ..index = math.min(open.index, rest.hunks.length - 1);
    });
    _drawAssistDifference();
    _showCurrentChange();
  }

  void _acceptChange(int index) {
    final review = _assist?.review;
    if (review == null || _assistBlocked != null) return;
    final result = review.accept(_controller.text, index);
    if (result == null) return;
    _assistDrawn = null;
    _controller.clearGitDiffDecorations();
    _replaceText(result.text);
    _keepReview(result.rest, accepted: true);
  }

  void _acceptAllChanges() {
    final review = _assist?.review;
    if (review == null || _assistBlocked != null) return;
    final after = review.acceptAll(_controller.text);
    if (after == null) return;
    _assistDrawn = null;
    _controller.clearGitDiffDecorations();
    _replaceText(after);
    _keepReview(ManagementEditReview(after, const []), accepted: true);
  }

  void _discardChange(int index) {
    final review = _assist?.review;
    if (review != null) _keepReview(review.discard(index));
  }

  void _discardAllChanges() {
    final review = _assist?.review;
    if (review != null) {
      _keepReview(ManagementEditReview(review.base, const []));
    }
  }

  /// Why nothing of the shown change can be applied at all.
  String? get _assistBlocked => switch (_assist?.target) {
    null => null,
    final target when !_isHere(target) =>
      'Open the file this change belongs to.',
    _ when _assistLarge => 'This file is too large to apply a change to.',
    _ => null,
  };

  /// Runs before the editor sees a key, while a change waits.
  KeyEventResult _assistShortcut(KeyEvent event) {
    final open = _assist;
    // Or the key that discarded would go on to delete words.
    if (event.logicalKey == _assistHeld) {
      if (event is KeyRepeatEvent) return KeyEventResult.handled;
      _assistHeld = null;
    }
    if (event is! KeyDownEvent ||
        open?.review == null ||
        !(_focusNode.hasFocus || _assistFocus.hasFocus)) {
      return KeyEventResult.ignored;
    }
    final keys = HardwareKeyboard.instance;
    final mod = Platform.isMacOS ? keys.isMetaPressed : keys.isControlPressed;
    final key = event.logicalKey;
    final typing =
        _assistFocus.hasFocus &&
        (_assistRunner().drafts[widget.tab.id]?.isNotEmpty ?? false);
    if (key == LogicalKeyboardKey.f5 && keys.isAltPressed) {
      _stepChange(keys.isShiftPressed ? -1 : 1);
    } else if (!mod || keys.isShiftPressed || keys.isAltPressed) {
      return KeyEventResult.ignored;
    } else if (key == LogicalKeyboardKey.enter) {
      _acceptAllChanges();
    } else if (key == LogicalKeyboardKey.backspace && !typing) {
      _discardAllChanges();
    } else if (key == LogicalKeyboardKey.keyY) {
      _acceptChange(open!.index);
    } else if (key == LogicalKeyboardKey.keyN) {
      _discardChange(open!.index);
    } else {
      return KeyEventResult.ignored;
    }
    _assistHeld = key;
    return KeyEventResult.handled;
  }

  EditorAssistRunner _assistRunner() {
    final sessions = _editorSessions;
    final runners = _assistRunners[sessions] ??= {};
    final workspaceId = widget.workspace.id;
    return runners[workspaceId] ??= () {
      final host = ref.read(runtimeHostClientProvider);
      final providers = ProviderScope.containerOf(context, listen: false);
      final runner = EditorAssistRunner(
        client: ManagementAgentClient(host.runtimeRequest),
        workspaceId: workspaceId,
        abandoned: () =>
            providers.read(workbenchControllerProvider).activeWorkspaceId !=
            workspaceId,
      );
      sessions.closedListeners.add(runner.cancelTab);
      return runner;
    }();
  }

  Widget? _editorAssistOverlay(BuildContext context, {required bool large}) {
    final open = _assist;
    _assistLarge = large;
    if (open == null) return null;
    final review = open.review;
    final lines = _changeLines();
    final box = EditorAssistBox(
      // Each tab has its own box, with its own words.
      key: ValueKey('editor-assist-${widget.tab.id}'),
      tabId: widget.tab.id,
      runner: _assistRunner()
        ..title = managementText(context, 'Editor Assistant - {name}', {
          'name': widget.workspace.name,
        }),
      settings: ref.read(settingsControllerProvider).aiAssist,
      source: DesktopEditorContextSource(
        state: () => ref.read(workbenchControllerProvider),
        editors: _editorSessions,
        openContext: (_) async {},
      ),
      target: open.target,
      proposal: open.proposal,
      changes: review?.hunks.length ?? 0,
      change: open.index,
      problem: open.proposal == null
          ? null
          : _assistBlocked ??
                (review == null
                    ? 'The answer does not fit this file, so nothing was '
                          'changed.'
                    : lines.contains(null)
                    ? 'The file changed where this belongs, so it was not '
                          'applied.'
                    : null),
      onAcceptAll: _acceptAllChanges,
      onDiscardAll: () {
        if (review == null) {
          // Nothing could be shown, so only the offer goes away.
          if (open.editId case final id?) _assistRunner().discarded.add(id);
          _rebuildForAssist(() => open.proposal = null);
        } else {
          _discardAllChanges();
        }
      },
      onStep: _stepChange,
      onProposal: _showProposal,
      onClose: _closeEditorAssist,
      focusNode: _assistFocus,
      onContinueInChat: (id) => ref
          .read(managementBotTabsProvider.notifier)
          .open(id, label: managementText(context, 'Editor Assistant')),
    );
    return Positioned.fill(
      child: AnimatedBuilder(
        animation: Listenable.merge([
          _verticalScrollController,
          _horizontalScrollController,
          _assistEdits,
        ]),
        child: box,
        builder: (context, child) => _assistLayers(context, child!),
      ),
    );
  }

  /// The buttons of each change in the code, and the box beside the current
  /// one or beside what was selected.
  Widget _assistLayers(BuildContext context, Widget box) {
    final open = _assist!;
    final review = open.review;
    final text = _controller.text;
    final lines = _changeLines();
    Rect? rectOf(int start, int end) =>
        _controller.getRangeRectInViewport?.call(start, end);
    Rect? anchor;
    final buttons = <Widget>[];
    for (final (index, line) in lines.indexed) {
      if (line == null) continue;
      final hunk = review!.hunks[index];
      final first = math.max(0, hunk.removed.isEmpty ? line - 1 : line);
      final last = math.max(first, line + hunk.removed.length - 1);
      final from = _editorOffset(text, _lineOffset(text, first));
      final to = _editorOffset(text, _lineOffset(text, last));
      final rect = rectOf(from, to);
      final height = rectOf(from, from)?.height;
      if (rect == null || height == null) continue;
      // With the new lines below, which are not lines of the text.
      final whole = Rect.fromLTRB(
        rect.left,
        rect.top,
        rect.right,
        rect.bottom + hunk.added.length * height,
      );
      if (index == open.index) anchor = whole;
      if (_assistBlocked == null) {
        buttons.add(
          Positioned(
            top: rect.top,
            right: 16,
            child: _ChangeButtons(
              current: index == open.index,
              onAccept: () => _acceptChange(index),
              onDiscard: () => _discardChange(index),
            ),
          ),
        );
      }
    }
    return Stack(
      children: [
        ...buttons,
        Positioned.fill(
          child: CustomSingleChildLayout(
            delegate: _BesideRange(anchor ?? rectOf(open.start, open.end)),
            child: box,
          ),
        ),
      ],
    );
  }
}

/// Accept and discard of one change, at its first line.
class const _ChangeButtons({
  required final bool current,
  required final VoidCallback onAccept,
  required final VoidCallback onDiscard,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final mod = Platform.isMacOS ? '\u2318' : 'Ctrl+';
    Widget button(String label, String key, VoidCallback onPressed) =>
        TextButton(
          onPressed: onPressed,
          style: TextButton.styleFrom(
            minimumSize: const Size(0, 24),
            padding: const EdgeInsets.symmetric(horizontal: 6),
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            textStyle: Theme.of(context).textTheme.labelSmall,
          ),
          child: Text(
            current
                ? '${managementText(context, label)} $mod$key'
                : managementText(context, label),
          ),
        );
    return Material(
      elevation: 2,
      borderRadius: BorderRadius.circular(6),
      color: Theme.of(context).colorScheme.surfaceContainerHighest,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          button('Accept', 'Y', onAccept),
          button('Discard', 'N', onDiscard),
        ],
      ),
    );
  }
}

/// Below the range, above it when there is no room below, and never over it.
/// It stays at the edge while the range is scrolled out of view.
class const _BesideRange(final Rect? range) extends SingleChildLayoutDelegate {
  static const _gap = 4.0;
  static const _margin = 8.0;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) {
    final height = constraints.maxHeight;
    final range = this.range;
    final room = range == null
        ? height
        : math.max(height - range.bottom, range.top) - _gap - _margin;
    return BoxConstraints(
      maxWidth: math.max(0, math.min(460, constraints.maxWidth - 2 * _margin)),
      maxHeight: math.max(
        0,
        math.min(480, math.max(room, math.min(160, height - 2 * _margin))),
      ),
    );
  }

  @override
  Offset getPositionForChild(Size size, Size childSize) {
    final range = this.range ?? const Rect.fromLTWH(_margin, _margin, 0, 0);
    final lowest = math.max(_margin, size.height - childSize.height - _margin);
    final below = range.bottom + _gap;
    final above = range.top - _gap - childSize.height;
    final double top;
    if (below + childSize.height <= size.height) {
      top = math.max(_margin, below);
    } else if (above >= 0) {
      top = math.min(above, lowest);
    } else {
      top = size.height - range.bottom >= range.top ? lowest : _margin;
    }
    final right = math.max(_margin, size.width - childSize.width - _margin);
    return Offset(range.left.clamp(_margin, right), top);
  }

  @override
  bool shouldRelayout(_BesideRange old) => old.range != range;
}

class _EditorAssistOpen({
  required final String tabId,

  /// What the box stays next to.
  required final int start,
  required final int end,
  final EditorEditTarget? target,
  final String? editId,
  var ManagementEditProposal? proposal,
  var ManagementEditReview? review,
}) {
  /// The change that the shortcuts act on.
  int index = 0;
}
