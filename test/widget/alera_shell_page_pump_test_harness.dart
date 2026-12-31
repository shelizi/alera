part of 'alera_shell_page_suite.dart';

Future<AleraDatabase> _openMemoryDb() async {
  return AleraDatabase(executor: NativeDatabase.memory());
}

Future<_ShellPumpHarness> _pumpShell(
  WidgetTester tester, {
  required WorkbenchState state,
  _FakeTerminalRuntime? terminalRuntime,
  ManagedWorkspaceRuntime managedWorkspaceRuntime =
      const _FakeManagedWorkspaceRuntime(),
  WorkspaceFolderOpener? workspaceFolderOpener,
  _ShellTestWorkbenchController? controller,
  EditorSessionRegistry? editorSessionRegistry,
  WorkspaceFileService? workspaceFiles,
  RuntimeHostClient? mcpRuntimeHostClient,
  McpWorkspaceFilePathResolver? mcpFilePathResolver,
  Map<ExternalEditorKind, ExternalEditorLauncher> mcpExternalEditorLaunchers =
      const <ExternalEditorKind, ExternalEditorLauncher>{},
  AleraSettings? settings,
  Map<String, AgentStatusEntry> agentStatuses =
      const <String, AgentStatusEntry>{},
  bool agentTitlesAvailable = false,
  bool automaticTitlesAvailable = false,
  bool terminalTransferAvailable = false,
  List<AgentType> installedAgents = const <AgentType>[],
  ExternalTerminalLauncher? externalTerminalLauncher,
  VoidCallback? onAgentHookInstallerCoordinatorStarted,
}) async {
  final shellController = controller ?? _ShellTestWorkbenchController(state);
  final runtime = terminalRuntime ?? _FakeTerminalRuntime();
  final terminalHostClient = FakeTerminalHostClient(
    attachment: TerminalHostAttachment(
      sessionId: 'shell-test-session',
      created: true,
      running: true,
      snapshot: Uint8List(0),
    ),
  );
  addTearDown(terminalHostClient.dispose);
  final settingsController = _ShellSettingsController(
    settings ?? AleraSettings.defaults,
  );
  final agentStatusController = _ShellTestAgentStatusController(agentStatuses);
  final db = await _openMemoryDb();
  addTearDown(db.close);

  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        aleraDatabaseProvider.overrideWith((ref) async => db),
        workbenchControllerProvider.overrideWith(() => shellController),
        workbenchTerminalTransferAvailabilityProvider.overrideWith(
          (ref) async => terminalTransferAvailable,
        ),
        agentProfilesProvider.overrideWith(() => _ShellAgentProfiles()),
        agentStatusControllerProvider.overrideWith(() => agentStatusController),
        agentQuotaStateProvider.overrideWith(
          () => _ShellAgentQuotaSnapshotList(
            state.activeWorkspace?.hostId ?? 'local',
          ),
        ),
        managedWorkspaceRuntimeProvider.overrideWithValue(
          managedWorkspaceRuntime,
        ),
        terminalRuntimeProvider.overrideWith((ref) => runtime),
        if (workspaceFiles != null)
          workspaceFileServiceProvider.overrideWithValue(workspaceFiles),
        terminalHostClientProvider.overrideWithValue(terminalHostClient),
        if (mcpRuntimeHostClient != null)
          runtimeHostClientProvider.overrideWithValue(mcpRuntimeHostClient),
        if (mcpRuntimeHostClient != null)
          terminalSessionTitleSourceProvider.overrideWithValue(
            const _McpNavigationTitleSource(),
          ),
        if (mcpFilePathResolver != null)
          mcpWorkspaceFilePathResolverProvider.overrideWithValue(
            mcpFilePathResolver,
          ),
        for (final entry in mcpExternalEditorLaunchers.entries)
          externalEditorLauncherForProvider(entry.key)
              .overrideWithValue(entry.value),
        terminalRuntimeBindingOverride(),
        if (editorSessionRegistry != null)
          editorSessionRegistryProvider.overrideWithValue(
            editorSessionRegistry,
          ),
        terminalHostWarmupCoordinatorProvider.overrideWith((ref) {}),
        agentHookReconciliationServiceProvider.overrideWithValue(
          const InertAgentHookReconciler(),
        ),
        if (onAgentHookInstallerCoordinatorStarted != null)
          agentHookInstallerCoordinatorProvider.overrideWith((ref) {
            onAgentHookInstallerCoordinatorStarted();
          }),
        settingsControllerProvider.overrideWith(() => settingsController),
        agentTitleAvailableProvider.overrideWith(
          (ref) async => agentTitlesAvailable,
        ),
        automaticTabTitleAvailableProvider.overrideWith(
          (ref) async => automaticTitlesAvailable,
        ),
        installedAgentClisProvider.overrideWith((ref) async => installedAgents),
        if (externalTerminalLauncher != null)
          externalTerminalLauncherProvider.overrideWith(
            (ref) => externalTerminalLauncher,
          ),
        installedExternalEditorsProvider.overrideWith(
          (ref) async => const <ExternalEditorSpec>[],
        ),
        resolvedExternalEditorProvider.overrideWith((ref) async => null),
        if (workspaceFolderOpener != null)
          workspaceFolderOpenerProvider.overrideWith(
            (ref) => workspaceFolderOpener,
          ),
      ],
      child: MaterialApp(
        home: AleraShellPage(key: const ValueKey<String>('alera-shell-page')),
      ),
    ),
  );
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 200));
  return _ShellPumpHarness(
    controller: shellController,
    runtime: runtime,
    agentStatus: agentStatusController,
  );
}

// Shell behavior tests use a finite animation window rather than global frame
// quiescence. A visible loading indicator or Agent spinner can keep ticking.
Future<void> _pumpShellTransitions(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 350));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 350));
  await tester.pump();
  expect(tester.takeException(), isNull);
}

class _ShellWatcherFileService extends WorkspaceFileService {
  final started = <String, String>{};
  final registered = <String, List<String>>{};
  final stopped = <String>[];
  final cancelled = <String>[];
  final _events =
      <
        String,
        StreamController<workspace_native.WorkspaceExplorerWatchBatch>
      >{};

  @override
  Future<workspace_native.WorkspaceExplorerWatcherHandle> startExplorerWatcher({
    required String workspacePath,
  }) async {
    final id = 'shell-watcher-${started.length}';
    started[id] = workspacePath;
    _events[id] =
        StreamController<workspace_native.WorkspaceExplorerWatchBatch>(
          onCancel: () async {
            cancelled.add(id);
          },
        );
    return workspace_native.WorkspaceExplorerWatcherHandle(id: id);
  }

  @override
  Future<void> updateExplorerWatcher({
    required workspace_native.WorkspaceExplorerWatcherHandle handle,
    required List<String> watchedRelativePaths,
  }) async {
    registered[handle.id] = List.of(watchedRelativePaths);
  }

  @override
  Stream<workspace_native.WorkspaceExplorerWatchBatch> watchExplorerEvents({
    required workspace_native.WorkspaceExplorerWatcherHandle handle,
  }) => _events[handle.id]!.stream;

  @override
  Future<void> stopExplorerWatcher({
    required workspace_native.WorkspaceExplorerWatcherHandle handle,
  }) async {
    stopped.add(handle.id);
    await _events.remove(handle.id)?.close();
  }
}

class _ShellAgentProfiles extends AgentProfiles {
  @override
  Future<List<AgentProfile>> build() async => const <AgentProfile>[];
}

class _ShellAgentQuotaSnapshotList extends AgentQuotaSnapshotList {
  _ShellAgentQuotaSnapshotList(this.hostId);

  final String hostId;

  @override
  Future<AgentQuotaState> build() async => AgentQuotaState.empty(hostId);
}
