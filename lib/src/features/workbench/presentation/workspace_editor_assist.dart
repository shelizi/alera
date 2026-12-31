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

  void _showProposal(EditorEditTarget target, String? proposal) {
    final place = _placeOf(target);
    final text = place == null ? target.text : _controller.text;
    _rebuildForAssist(
      () => _assist = _EditorAssistOpen(
        tabId: widget.tab.id,
        start: _editorOffset(text, place?.$1 ?? target.start),
        end: _editorOffset(text, place?.$2 ?? target.end),
        target: target,
        proposal: proposal,
      ),
    );
    _drawAssistDifference();
  }

  void _closeEditorAssist() {
    _rebuildForAssist(() => _assist = null);
    _drawAssistDifference();
    _focusNode.requestFocus();
  }

  /// A change belongs to one file of one tab and is shown nowhere else.
  bool _isHere(EditorEditTarget target) =>
      target.tabId == widget.tab.id && target.path == widget.tab.filePath;

  (int, int)? _placeOf(EditorEditTarget target) => _isHere(target)
      ? managementEditPlace(
          target.text,
          target.start,
          target.end,
          _controller.text,
        )
      : null;

  /// Marks the lines that would go and shows the new ones after them, without
  /// touching the text.
  void _drawAssistDifference() {
    final open = _assist;
    final (target, proposal) = (open?.target, open?.proposal);
    if (target == null || proposal == null) {
      if (_assistDrawn != null) {
        _assistDrawn = null;
        _controller.clearGitDiffDecorations();
      }
      return;
    }
    // Set first: the editor tells of its new marks as of any change.
    final text = _assistDrawn = _controller.text;
    final place = _placeOf(target);
    if (place == null) {
      _controller.clearGitDiffDecorations();
      return;
    }
    final lines = managementEditLines(
      text,
      place.$1,
      place.$2,
      managementEditInsertion(text, place.$1, place.$2, proposal),
    );
    _controller.setGitDiffDecorations(
      addedRanges: [
        if (lines.removed.isNotEmpty)
          (lines.line, lines.line + lines.removed.length - 1),
      ],
      removedRanges: [
        if (lines.added.isNotEmpty)
          (
            afterLine: lines.line + lines.removed.length - 1,
            content: lines.added.join('\n'),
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
    if (_assist?.proposal == null || _assistDrawn == _controller.text) return;
    scheduleMicrotask(() {
      if (!mounted) return;
      _drawAssistDifference();
      _rebuildForAssist(() {});
    });
  }

  bool _applyProposal(EditorEditTarget target, String proposal) {
    final place = _placeOf(target);
    if (place == null) return false;
    final text = _controller.text;
    final inserted = managementEditInsertion(
      text,
      place.$1,
      place.$2,
      proposal,
    );
    _assistDrawn = null;
    _controller.clearGitDiffDecorations();
    // One step to undo, and nothing is saved.
    _controller.replaceRange(
      _editorOffset(text, place.$1),
      _editorOffset(text, place.$2),
      inserted,
    );
    return true;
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
    if (open == null || open.tabId != widget.tab.id) return null;
    final box = EditorAssistBox(
      key: const Key('editor-assist'),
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
      applicable: switch (open.target) {
        null => null,
        final target when !_isHere(target) =>
          'Open the file this change belongs to.',
        _ when large => 'This file is too large to apply a change to.',
        final target when _placeOf(target) == null =>
          'The file changed where this belongs, so it was not applied.',
        _ => null,
      },
      apply: _applyProposal,
      onProposal: _showProposal,
      onClose: _closeEditorAssist,
      focusNode: _assistFocus,
      onOpenChat: (id) => ref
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
        builder: (context, child) => CustomSingleChildLayout(
          delegate: _BesideRange(
            _controller.getRangeRectInViewport?.call(open.start, open.end),
          ),
          child: child,
        ),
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

class const _EditorAssistOpen({
  required final String tabId,

  /// What the box stays next to.
  required final int start,
  required final int end,
  final EditorEditTarget? target,
  final String? proposal,
});
