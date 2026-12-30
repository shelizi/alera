part of 'workspace_explorer_test.dart';

Future<void> _pumpExplorer(
  WidgetTester tester,
  _FakeWorkspaceFileService service, {
  Workspace? workspace,
  WorkspaceExplorerExpansionStore? expansionStore,
  ValueChanged<String>? onOpenFile,
  ValueChanged<String>? onOpenFileBeside,
  ValueChanged<String>? onOpenFilePermanently,
  ValueChanged<String>? onOpenFileInAlera,
  DateTime Function()? now,
  Future<void> Function(String oldPath, String newPath)? onPathMoved,
  EditorSessionRegistry? registry,
  WorkspaceFolderOpener? folderOpener,
  ExternalEditorLauncher? externalEditorLauncher,
  GitBackend? gitBackend,
  String? focusedSourceControlRoot,
  Future<bool> Function(String relativePath)? onFocusSourceControlFolder,
  VoidCallback? onClearSourceControlRoot,
}) async {
  await tester.pumpWidget(
    _withWorkspaceFiles(
      service,
      expansionStore: expansionStore,
      registry: registry,
      folderOpener: folderOpener,
      externalEditorLauncher: externalEditorLauncher,
      gitBackend: gitBackend,
      child: MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 320,
            height: 480,
            child: WorkspaceExplorer(
              workspace: workspace ?? _workspace(),
              mode: .hideIgnored,
              onModeChanged: (_) {},
              showHiddenFiles: false,
              onShowHiddenFilesChanged: (_) {},
              onOpenFile: onOpenFile ?? (_) {},
              onOpenFileBeside: onOpenFileBeside,
              onOpenFilePermanently: onOpenFilePermanently,
              onOpenFileInAlera: onOpenFileInAlera,
              now: now ?? DateTime.now,
              focusedSourceControlRoot: focusedSourceControlRoot,
              onFocusSourceControlFolder: onFocusSourceControlFolder,
              onClearSourceControlRoot: onClearSourceControlRoot,
              onPathMoved: onPathMoved ?? (_, _) async {},
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

class const _WorkspaceExplorerModeHarness() extends StatefulWidget {
  @override
  State<_WorkspaceExplorerModeHarness> createState() =>
      _WorkspaceExplorerModeHarnessState();
}

class _WorkspaceExplorerModeHarnessState
    extends State<_WorkspaceExplorerModeHarness> {
  WorkspaceExplorerMode _mode = .hideIgnored;
  bool _showHiddenFiles = false;

  @override
  Widget build(BuildContext context) {
    return WorkspaceExplorer(
      workspace: _workspace(),
      mode: _mode,
      onModeChanged: (mode) => setState(() => _mode = mode),
      showHiddenFiles: _showHiddenFiles,
      onShowHiddenFilesChanged: (show) =>
          setState(() => _showHiddenFiles = show),
      onOpenFile: (_) {},
      onPathMoved: (_, _) async {},
    );
  }
}

class const _SwitchingWorkspaceExplorerHarness({
  required final Workspace first,
  required final Workspace second,
  required final ValueChanged<String> onOpenFile,
}) extends StatefulWidget {
  @override
  State<_SwitchingWorkspaceExplorerHarness> createState() =>
      _SwitchingWorkspaceExplorerHarnessState();
}

class _SwitchingWorkspaceExplorerHarnessState
    extends State<_SwitchingWorkspaceExplorerHarness> {
  bool _showSecond = false;

  @override
  Widget build(BuildContext context) => Column(
    children: <Widget>[
      TextButton(
        onPressed: () => setState(() => _showSecond = !_showSecond),
        child: const Text('Switch workspace'),
      ),
      Expanded(
        child: WorkspaceExplorer(
          workspace: _showSecond ? widget.second : widget.first,
          mode: .hideIgnored,
          onModeChanged: (_) {},
          showHiddenFiles: false,
          onShowHiddenFilesChanged: (_) {},
          onOpenFile: widget.onOpenFile,
          onPathMoved: (_, _) async {},
        ),
      ),
    ],
  );
}

Widget _withWorkspaceFiles(
  _FakeWorkspaceFileService service, {
  required Widget child,
  WorkspaceExplorerExpansionStore? expansionStore,
  EditorSessionRegistry? registry,
  WorkspaceFolderOpener? folderOpener,
  ExternalEditorLauncher? externalEditorLauncher,
  GitBackend? gitBackend,
}) {
  return ProviderScope(
    overrides: [
      settingsControllerProvider.overrideWithValue(AleraSettings.defaults),
      workspaceFileServiceProvider.overrideWithValue(service),
      workspaceExplorerExpansionStoreProvider.overrideWithValue(expansionStore),
      gitBackendProvider.overrideWithValue(gitBackend ?? FakeGitBackend()),
      if (folderOpener != null)
        workspaceFolderOpenerProvider.overrideWithValue(folderOpener),
      installedExternalEditorsProvider.overrideWith(
        (ref) async => externalEditorLauncher == null
            ? const <ExternalEditorSpec>[]
            : <ExternalEditorSpec>[
                externalEditorSpecs[ExternalEditorKind.zed]!,
              ],
      ),
      resolvedExternalEditorProvider.overrideWith(
        (ref) async => externalEditorLauncher == null
            ? null
            : externalEditorSpecs[ExternalEditorKind.zed],
      ),
      if (externalEditorLauncher != null) ...[
        externalEditorLauncherProvider.overrideWithValue(
          externalEditorLauncher,
        ),
        externalEditorLauncherForProvider.overrideWith(
          (ref, kind) => externalEditorLauncher,
        ),
      ],
      if (registry != null)
        editorSessionRegistryProvider.overrideWithValue(registry),
    ],
    child: child,
  );
}

Widget _workspaceContextSidebar(
  Workspace workspace, {
  WorkbenchViewPrefs? prefs,
  double maxWidth = AleraTokens.rightSidebarMaxWidth,
  ValueChanged<double>? onResize,
}) {
  return WorkspaceContextSidebar(
    workspace: workspace,
    prefs: prefs ?? .defaults,
    maxWidth: maxWidth,
    onToggleVisible: () {},
    onResize: onResize ?? (_) {},
    onSetContextPanelTab: (_) {},
    onSetExplorerMode: (_) {},
    onSetShowHiddenFiles: (_) {},
    onSetGitDiffViewMode: (_) {},
    onSetGitDiffGroupMode: (_) {},
    onOpenFile: (_) {},
    onOpenGitDiff: ({
      relativePath,
      area,
      gitDiffRoot,
      required scope,
      bool preview = false,
    }) async {},
    onOpenGitCommitDiff: ({
      relativePath,
      oldPath,
      required scope,
      gitDiffRoot,
      required commitOid,
      parentOid,
      required compareRef,
      subject,
      message,
      bool preview = false,
    }) async {},
    onOpenSearchMatch: (_) {},
    onPathMoved: (_, _) async {},
  );
}

class _FakeWorkspaceFolderOpener() extends WorkspaceFolderOpener {
  this : super(processRunner: _NoopProcessRunner(), platform: .macos);

  final List<String> revealedPaths = <String>[];
  final List<String> defaultOpenedPaths = <String>[];

  @override
  Future<WorkspaceFolderOpenResult> reveal(String path) async {
    revealedPaths.add(path);
    return const WorkspaceFolderOpenResult.success();
  }

  @override
  Future<WorkspaceFolderOpenResult> openWithDefaultApplication(
    String path,
  ) async {
    defaultOpenedPaths.add(path);
    return const WorkspaceFolderOpenResult.success();
  }
}

class _FakeExternalEditorLauncher implements ExternalEditorLauncher {
  final List<String> workspacePaths = <String>[];
  final List<ExternalEditorOpenRequest> fileRequests =
      <ExternalEditorOpenRequest>[];

  @override
  Future<ExternalEditorAvailability> checkAvailability() async =>
      const ExternalEditorAvailability(available: true);

  @override
  Future<bool> isInstalled() async => true;

  @override
  Future<ExternalEditorLaunchResult> openFile(
    ExternalEditorOpenRequest request,
  ) async {
    fileRequests.add(request);
    return ExternalEditorLaunchResultFactories.opened;
  }

  @override
  Future<ExternalEditorLaunchResult> openFiles(
    ExternalEditorOpenFilesRequest request,
  ) async => ExternalEditorLaunchResultFactories.opened;

  @override
  Future<ExternalEditorLaunchResult> openWorkspace(String workspacePath) async {
    workspacePaths.add(workspacePath);
    return ExternalEditorLaunchResultFactories.opened;
  }
}

class _NoopProcessRunner implements ProcessRunner {
  @override
  Future<ProcessRunOutput> run(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
  }) async {
    return const ProcessRunOutput(exitCode: 0, stdout: '', stderr: '');
  }

  @override
  Future<StartedProcess> start(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
    bool includeParentEnvironment = true,
  }) {
    throw UnimplementedError();
  }
}

Workspace _workspace({
  String id = 'workspace-1',
  String name = 'alera',
  String path = '/repo/alera',
}) {
  final now = DateTime.utc(2026);
  return Workspace(
    id: id,
    projectId: 'project-1',
    name: name,
    path: path,
    createdAt: now,
    updatedAt: now,
    kind: .main,
    status: .active,
  );
}

native.WorkspaceFileEntry _file(
  String relativePath, {
  native.WorkspaceFileGitStatus? gitStatus,
  bool isHidden = false,
  int modifiedMillis = 0,
}) {
  return _entry(
    relativePath: relativePath,
    kind: native.WorkspaceFileKind.file,
    hasChildrenHint: false,
    gitStatus: gitStatus,
    isHidden: isHidden,
    modifiedMillis: modifiedMillis,
  );
}

native.WorkspaceFileEntry _directory(
  String relativePath, {
  required bool hasChildrenHint,
  native.WorkspaceFileGitStatus? gitStatus,
  bool isHidden = false,
}) {
  return _entry(
    relativePath: relativePath,
    kind: native.WorkspaceFileKind.directory,
    hasChildrenHint: hasChildrenHint,
    gitStatus: gitStatus,
    isHidden: isHidden,
  );
}

native.WorkspaceFileEntry _entry({
  required String relativePath,
  required native.WorkspaceFileKind kind,
  required bool hasChildrenHint,
  native.WorkspaceFileGitStatus? gitStatus,
  bool isHidden = false,
  int modifiedMillis = 0,
}) {
  return native.WorkspaceFileEntry(
    relativePath: relativePath,
    name: relativePath.split('/').last,
    kind: kind,
    size: .zero,
    modifiedMillis: modifiedMillis,
    contentToken: '$relativePath-token',
    isIgnored: false,
    isHidden: isHidden,
    isSymlink: false,
    isProtected: false,
    hasChildrenHint: hasChildrenHint,
    gitStatus: gitStatus,
  );
}
