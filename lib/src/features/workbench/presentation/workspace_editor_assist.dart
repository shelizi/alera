part of 'workspace_editor_surface.dart';

/// Kept beside the editors, so a request goes on while its box is closed.
final _assistRunners = Expando<Map<String, EditorAssistRunner>>();

extension _WorkspaceEditorAssist on _WorkspaceEditorSurfaceState {
  void _openEditorAssist() {
    if (_loading || _loadError != null || widget.tab.filePath == null) return;
    _rebuildForAssist(() => _assist ??= const _EditorAssistOpen());
  }

  void _showProposal(EditorEditTarget target, String proposal) {
    _rebuildForAssist(
      () => _assist = _EditorAssistOpen(target: target, proposal: proposal),
    );
  }

  void _closeEditorAssist() {
    _rebuildForAssist(() => _assist = null);
    _focusNode.requestFocus();
  }

  EditorAssistRunner _assistRunner() {
    final runners = _assistRunners[_editorSessions] ??= {};
    final host = ref.read(runtimeHostClientProvider);
    return _assistHeld = runners[widget.workspace.id] ??= EditorAssistRunner(
      client: ManagementAgentClient(host.runtimeRequest),
      workspaceId: widget.workspace.id,
      title: 'Editor Assistant - ${widget.workspace.name}',
    );
  }

  /// Where [target] is now, or null when it cannot be told exactly.
  (int, int)? _placeOf(EditorEditTarget target) {
    final text = _controller.text;
    if (target.original.isEmpty) {
      return text == target.text ? (target.start, target.end) : null;
    }
    if (target.end <= text.length &&
        text.substring(target.start, target.end) == target.original) {
      return (target.start, target.end);
    }
    final first = text.indexOf(target.original);
    if (first < 0 || text.indexOf(target.original, first + 1) >= 0) return null;
    return (first, first + target.original.length);
  }

  bool _applyProposal(EditorEditTarget target, String proposal) {
    final place = _placeOf(target);
    if (place == null) return false;
    // One step to undo, and nothing is saved.
    _controller.replaceRange(place.$1, place.$2, proposal);
    return true;
  }

  Widget? _editorAssistOverlay(BuildContext context, {required bool large}) {
    final open = _assist;
    if (open == null) return null;
    return Positioned(
      right: 16,
      top: 8,
      child: EditorAssistBox(
        key: const Key('editor-assist'),
        runner: _assistRunner(),
        settings: ref.read(settingsControllerProvider).aiAssist,
        source: DesktopEditorContextSource(
          state: () => ref.read(workbenchControllerProvider),
          editors: _editorSessions,
          openContext: (_) async {},
        ),
        target: open.target,
        proposal: open.proposal,
        canApply: !large,
        apply: _applyProposal,
        onClose: _closeEditorAssist,
        onOpenChat: (id) => ref
            .read(managementBotTabsProvider.notifier)
            .open(id, label: 'Editor Assistant'),
      ),
    );
  }
}

class const _EditorAssistOpen({
  final EditorEditTarget? target,
  final String? proposal,
});
