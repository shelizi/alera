part of 'workspace_tabs_screen.dart';

typedef _EditorDraftKey = ({
  String host,
  String workspace,
  String tab,
  String path,
});

/// Only persisted, ordinary workspace-relative files can be opened.
String? _desktopEditorPath(WorkspaceTabSummary tab) {
  final payload = tab.payload;
  final path = payload['filePath'];
  if (payload['untitled'] == true ||
      payload['externalFilePath'] != null ||
      payload['fileRole'] != null ||
      path is! String ||
      path.isEmpty ||
      path.length > 4096 ||
      path.contains('\\') ||
      path.contains(':') ||
      path.contains('\u0000') ||
      path
          .split('/')
          .any(
            (part) =>
                part.isEmpty ||
                part == '.' ||
                part == '..' ||
                const {'.git', '.hg', '.svn'}.contains(part.toLowerCase()),
          )) {
    return null;
  }
  return path;
}

class _DesktopEditorTab extends ConsumerStatefulWidget {
  const _DesktopEditorTab({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.path,
    required this.draft,
    required this.onDraftChanged,
    required this.onSavingChanged,
    required this.navigationTargetBlocked,
  });

  final String hostId;
  final String workspaceId;
  final String? path;
  final MobileWorkspaceEditorDraft? draft;
  final ValueChanged<MobileWorkspaceEditorDraft?> onDraftChanged;
  final ValueChanged<bool> onSavingChanged;
  final bool Function(String path) navigationTargetBlocked;

  @override
  ConsumerState<_DesktopEditorTab> createState() => _DesktopEditorTabState();
}

class _DesktopEditorTabState extends ConsumerState<_DesktopEditorTab> {
  // Freeze the initial draft on mount; parent notifications update the saved
  // route record, not the live editor controller or its undo history.
  late final _initialDraft = widget.draft;
  late Future<({MobileWorkspaceTextPreview preview, bool writable})>? _file;

  @override
  void initState() {
    super.initState();
    _file = widget.path == null || _initialDraft != null ? null : _read();
  }

  Future<({MobileWorkspaceTextPreview preview, bool writable})> _read() async {
    final path = widget.path!;
    final workspaceId = widget.workspaceId;
    final client = await ref.read(
      hostConnectionControllerProvider(widget.hostId).future,
    );
    if (!client.supportsCodexWorkspaceFiles) {
      throw StateError('This Host does not support workspace files.');
    }
    final preview = await loadWorkspaceTextPreview(
      (offset, length) => client.readWorkspaceFile(
        workspaceId: workspaceId,
        relativePath: path,
        offset: offset,
        length: length,
      ),
    );
    if (preview.relativePath != path) {
      throw const FormatException('Host returned another file.');
    }
    return (preview: preview, writable: client.supportsWorkspaceTextEdit);
  }

  Widget _editor(
    String text,
    String sha, {
    TextEditingValue? draft,
    bool autosaveBlocked = false,
  }) => WorkspaceTextEditorScreen(
    hostId: widget.hostId,
    workspaceId: widget.workspaceId,
    relativePath: widget.path!,
    originalText: text,
    originalSha256: sha,
    embedded: true,
    initialDraft: draft,
    initialAutosaveBlocked: autosaveBlocked,
    onDraftChanged: widget.onDraftChanged,
    onSavingChanged: widget.onSavingChanged,
    navigationTargetBlocked: widget.navigationTargetBlocked,
  );

  @override
  Widget build(BuildContext context) {
    if (widget.path != null) {
      ref.watch(hostConnectionControllerProvider(widget.hostId));
    }
    if (widget.path == null) {
      return const Center(
        child: Padding(
          padding: AleraTokens.contentPadding,
          child: MobileText(
            'External, untitled and special editor tabs are not available on mobile.',
            textAlign: TextAlign.center,
          ),
        ),
      );
    }
    if (_initialDraft case final draft?) {
      return _editor(
        draft.originalText,
        draft.originalSha256,
        draft: draft.value,
        autosaveBlocked: draft.autosaveBlocked,
      );
    }
    return FutureBuilder(
      future: _file,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const Center(child: CircularProgressIndicator());
        }
        if (snapshot.hasError) {
          return Center(
            child: Padding(
              padding: AleraTokens.contentPadding,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    mobileText(context, 'Could not open file: {error}', {
                      'error': snapshot.error.toString(),
                    }),
                    textAlign: TextAlign.center,
                  ),
                  TextButton.icon(
                    icon: const Icon(Icons.refresh),
                    label: const MobileText('Retry'),
                    onPressed: () => setState(() => _file = _read()),
                  ),
                ],
              ),
            ),
          );
        }
        final data = snapshot.requireData;
        final preview = data.preview;
        if (data.writable && preview.originalSha256 != null) {
          return _editor(preview.text, preview.originalSha256!);
        }
        return WorkspaceFileViewerScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          relativePath: widget.path!,
          embedded: true,
          initialPreview: preview,
        );
      },
    );
  }
}
