import 'dart:async';
import 'dart:io';

import 'package:alera/src/app/app.dart';
import 'package:alera/src/app/providers.dart';
import 'package:alera/src/features/projects/application/project_service.dart';
import 'package:alera/src/features/projects/application/projects_service.dart';
import 'package:alera/src/features/projects/infra/drift_project_config_repository.dart';
import 'package:alera/src/features/projects/infra/drift_project_repository.dart';
import 'package:alera/src/features/projects/presentation/add_project_dialog.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/settings/infra/drift_settings_repository.dart';
import 'package:alera/src/features/workbench/application/terminal_runtime_lifecycle.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera/src/features/workbench/presentation/workspace_markdown_viewer_surface.dart';
import 'package:alera/src/rust/frb_generated.dart';
import 'package:flutter/services.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/infra/drift_workbench_repository.dart';
import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_client.dart';
import 'package:alera/src/features/workbench/presentation/terminal_runtime.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera/src/shared/infra/storage/drift_database.dart';

import '../test/widget/inert_agent_hook_reconciler.dart';
import 'e2e_git_backend.dart';

import 'package:drift/native.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:path/path.dart' as p;

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('adds a local folder and opens its terminal workspace', (
    tester,
  ) async {
    await RustLib.init();
    final tempRoot = await Directory.systemTemp.createTemp('alera-e2e-');
    addTearDown(() async {
      if (tempRoot.existsSync()) {
        await tempRoot.delete(recursive: true);
      }
    });
    // Short unique name: avoids collisions with leftover runtime-host projects
    // from prior local runs, without overflowing the explorer path toolbar.
    final projectName = 'e2e-${DateTime.now().millisecondsSinceEpoch % 100000}';
    final projectDir = Directory(p.join(tempRoot.path, projectName))
      ..createSync(recursive: true);
    const previewPath = 'split-verification.md';
    File(p.join(projectDir.path, previewPath))
        .writeAsStringSync('# Split acceptance\n\nNative desktop fixture.');

    final db = AleraDatabase(executor: NativeDatabase.memory());
    var dbClosed = false;
    Future<void> closeDb() async {
      if (dbClosed) {
        return;
      }
      dbClosed = true;
      await db.close();
    }

    addTearDown(closeDb);

    final terminalRuntime = _E2eTerminalRuntime();
    addTearDown(terminalRuntime.dispose);

    // Keep the smoke flow on Drift-backed repositories so CI does not need a
    // live terminal-host process for project/workspace persistence. The product
    // path still exercises the real workbench UI and dialogs; only the host IPC
    // boundary is replaced.
    final projectRepository = DriftProjectRepository(db);
    final workbenchRepository = DriftWorkbenchRepository(db);
    final projectConfigRepository = DriftProjectConfigRepository(db);
    final settingsRepository = DriftSettingsRepository(db);
    // Seed a deterministic English language for the real SettingsController.
    // Unlike overriding its value, this preserves .notifier for shell features
    // (such as GitHub star prompts) that call controller methods during E2E.
    await settingsRepository.save(
      AleraSettings.defaults.copyWith(
        general: GeneralSettings.defaults.copyWith(
          language: AppLanguage.english,
        ),
      ),
    );
    const gitBackend = E2eGitBackend();
    final projectsService = ProjectsService(
      projectService: ProjectService(gitBackend),
      projectRepository: projectRepository,
      removeProjectConfigOverride: projectConfigRepository.remove,
    );

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          aleraDatabaseProvider.overrideWith((ref) {
            ref.onDispose(closeDb);
            // Match main's completed desktop bootstrap before mounting the app.
            return db;
          }),
          projectRepositoryProvider.overrideWithValue(projectRepository),
          projectsServiceProvider.overrideWithValue(projectsService),
          workbenchRepositoryProvider.overrideWithValue(workbenchRepository),
          projectConfigRepositoryProvider.overrideWithValue(
            projectConfigRepository,
          ),
          settingsRepositoryProvider.overrideWithValue(settingsRepository),
          managedWorkspaceRuntimeProvider.overrideWithValue(null),
          gitBackendProvider.overrideWithValue(gitBackend),
          terminalRuntimeProvider.overrideWith((ref) => terminalRuntime),
          terminalRuntimeBindingOverride(),
          // Match main's title-only terminal metadata binding, which
          // Resource Manager's status bar reads during real desktop tests.
          terminalSessionTitleSourceOverride(),
          agentHookReconciliationServiceProvider.overrideWithValue(
            const InertAgentHookReconciler(),
          ),
          // A real Host finds the home folder through the system and would
          // remove the installed hooks of whoever runs this flow.
          socketTerminalHostClientProvider.overrideWith((ref) {
            final client = SocketTerminalHostClient(
              launcher: const _UnavailableHostLauncher(),
              applicationSupportDirectory: () async =>
                  Directory(p.join(tempRoot.path, 'support')),
            );
            ref.onDispose(client.dispose);
            return client;
          }),
        ],
        child: const AleraApp(),
      ),
    );

    await _pumpUntilFound(tester, find.text('No projects yet'));

    await tester.tap(find.text('Add Project').last);
    await _pumpUntilFound(tester, find.byType(AddProjectDialog));

    final projectPathField = find.descendant(
      of: find.byType(AddProjectDialog),
      matching: find.byType(TextField),
    );
    await tester.enterText(projectPathField.first, projectDir.path);
    await tester.pump();

    final submitButton = find.descendant(
      of: find.byType(AddProjectDialog),
      matching: find.widgetWithText(FilledButton, 'Add Project'),
    );
    await tester.tap(submitButton);

    final workspace = await _pumpUntilWorkspaceCreated(
      tester,
      projectRepository: projectRepository,
      workbenchRepository: workbenchRepository,
      workspacePath: projectDir.path,
    );
    final workspaceRow = find.byKey(
      ValueKey<String>('workspace-row:regular:${workspace.id}'),
    );
    await _pumpUntilFound(tester, workspaceRow);
    await tester.ensureVisible(workspaceRow);
    await tester.pumpAndSettle();
    await tester.tap(workspaceRow);
    final newTabButton = find
        .byKey(const ValueKey<String>('workbench-new-tab-button'))
        .first;
    await _pumpUntilFound(tester, find.text('E2E terminal: Terminal 1'));
    await _pumpUntilFound(tester, newTabButton);

    await tester.tap(newTabButton);
    final newTerminalItem = find.byKey(
      const ValueKey<String>('workbench-new-terminal-menu-item'),
    );
    await _pumpUntilFound(tester, newTerminalItem);
    // Finding the popup entry can precede the menu's first completed paint.
    // Wait until its route animation/layout settles before hit testing it.
    await tester.pumpAndSettle();
    await tester.tap(newTerminalItem);
    await _pumpUntilFound(tester, find.text('E2E terminal: Terminal 2'));

    expect(
      terminalRuntime.startedTitles,
      containsAll(<String>['Terminal 1', 'Terminal 2']),
    );

    final container = ProviderScope.containerOf(
      tester.element(
        find.byKey(const ValueKey<String>('workbench-new-tab-button')).first,
      ),
      listen: false,
    );
    final before = container
        .read(workbenchControllerProvider)
        .layoutFor(workspace.id)!;
    final origin = before.activeGroupId;
    final originTab = before.activeTabId!;
    final terminal =
        terminalRuntime.peekSession(originTab)! as _E2eTerminalSessionHandle;
    terminal.requestFocus();
    await tester.pump();
    expect(terminal._focusNode.hasPrimaryFocus, isTrue);
    final modifier = Platform.isMacOS
        ? LogicalKeyboardKey.metaLeft
        : LogicalKeyboardKey.controlLeft;
    await tester.sendKeyDownEvent(modifier);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyP);
    await tester.sendKeyUpEvent(modifier);
    final input = find.byKey(const ValueKey<String>('quick-open-query-input'));
    await _pumpUntilFound(tester, input);
    await tester.enterText(input, previewPath);
    final result = find.descendant(
      of: find.byKey(const ValueKey<String>('quick-open-results')),
      matching: find.text(previewPath),
    );
    await _pumpUntilFound(tester, result);
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(modifier);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    await tester.tap(result);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    await tester.sendKeyUpEvent(modifier);
    await _pumpUntilFound(tester, find.byType(WorkspaceMarkdownViewerSurface));
    await _pumpUntilFound(
      tester,
      find.textContaining('Native desktop fixture.', findRichText: true),
    );
    final after = container.read(workbenchControllerProvider);
    final opened = after
        .tabsFor(workspace.id)
        .singleWhere(
          (tab) =>
              tab.kind == WorkspaceTabKind.markdownViewer &&
              tab.filePath == previewPath,
        );
    final layout = after.layoutFor(workspace.id)!;
    expect(layout.paneGroupIds, hasLength(before.paneGroupIds.length + 1));
    expect(layout.groupIdForTab(originTab), origin);
    expect(layout.groupIdForTab(opened.id), isNot(origin));
    expect(opened.isPreview, isTrue);
    expect(find.text('E2E terminal: Terminal 2'), findsOneWidget);
  });
}

Future<Workspace> _pumpUntilWorkspaceCreated(
  WidgetTester tester, {
  required DriftProjectRepository projectRepository,
  required DriftWorkbenchRepository workbenchRepository,
  required String workspacePath,
}) async {
  for (var attempt = 0; attempt < 100; attempt++) {
    await tester.pump(const Duration(milliseconds: 100));
    final projects = await projectRepository.listAll();
    for (final project in projects) {
      final workspaces = await workbenchRepository.listWorkspaces(project.id);
      for (final workspace in workspaces) {
        if (workspace.path == workspacePath) {
          return workspace;
        }
      }
    }
  }
  fail('Expected workspace to be persisted for path: $workspacePath');
}

Future<void> _pumpUntilFound(
  WidgetTester tester,
  Finder finder, {
  int attempts = 200,
}) async {
  for (var attempt = 0; attempt < attempts; attempt += 1) {
    await tester.pump(const Duration(milliseconds: 50));
    if (tester.any(finder)) {
      return;
    }
  }
  final visibleText = tester
      .widgetList<Text>(find.byType(Text))
      .map((widget) => widget.data)
      .whereType<String>()
      .take(40)
      .join(' | ');
  fail('Expected to find $finder. Visible text: $visibleText');
}

class const _UnavailableHostLauncher() implements TerminalHostProcessLauncher {
  @override
  Future<void> start({
    required String runtimeDir,
    required String controlFilePath,
    required String token,
    required TerminalHostConfig config,
  }) async => throw StateError('the smoke flow runs without a Host');
}

class _E2eTerminalRuntime implements TerminalRuntime {
  final Map<String, _E2eTerminalSessionHandle> _sessions =
      <String, _E2eTerminalSessionHandle>{};
  final StreamController<TerminalRuntimeExitEvent> _exitController =
      StreamController<TerminalRuntimeExitEvent>.broadcast();

  @override
  Stream<TerminalRuntimeExitEvent> get exits => _exitController.stream;

  Iterable<String> get startedTitles => _sessions.values
      .where((session) => session.isRunning)
      .map((session) => session.displayTitle);

  @override
  TerminalSessionHandle? peekSession(String tabId) => _sessions[tabId];

  @override
  void requestFocus({
    required Workspace workspace,
    required WorkspaceTabRecord tab,
  }) {
    sessionFor(workspace: workspace, tab: tab).requestFocus();
  }

  @override
  void setActiveWorkspace(String? workspaceId) {}

  @override
  TerminalSessionHandle sessionFor({
    required Workspace workspace,
    required WorkspaceTabRecord tab,
  }) {
    return _sessions.putIfAbsent(
      tab.id,
      () => _E2eTerminalSessionHandle(workspace: workspace, tab: tab),
    );
  }

  @override
  void closeTab(String tabId) {
    _sessions.remove(tabId)?.dispose();
  }

  @override
  void closeWorkspace(String workspaceId) {
    final tabIds = _sessions.entries
        .where((entry) => entry.value.workspaceId == workspaceId)
        .map((entry) => entry.key)
        .toList(growable: false);
    for (final tabId in tabIds) {
      closeTab(tabId);
    }
  }

  @override
  void releaseTab(String tabId) => closeTab(tabId);

  @override
  void releaseWorkspace(String workspaceId) => closeWorkspace(workspaceId);

  @override
  void dispose() {
    for (final session in _sessions.values) {
      session.dispose();
    }
    _sessions.clear();
    unawaited(_exitController.close());
  }
}

class _E2eTerminalSessionHandle({
  required final Workspace workspace,
  required final WorkspaceTabRecord tab,
}) extends TerminalSessionHandle {
  bool _started = false;
  final _focusNode = FocusNode(debugLabel: 'E2E Terminal');

  @override
  String get displayTitle => tab.title;

  @override
  late final ValueListenable<String> titleListenable = ValueNotifier<String>(
    displayTitle,
  );

  @override
  String? get errorMessage => null;

  @override
  bool get isRunning => _started;

  @override
  bool get isStarting => false;

  @override
  String get tabId => tab.id;

  @override
  String get workspaceId => workspace.id;

  @override
  Widget buildView({
    Key? key,
    bool autofocus = false,
    FocusOnKeyEventCallback? onKeyEvent,
  }) {
    return Focus(
      key: key,
      focusNode: _focusNode,
      autofocus: autofocus,
      onKeyEvent: onKeyEvent,
      child: Center(child: Text('E2E terminal: ${tab.title}')),
    );
  }

  @override
  Future<void> ensureStarted() async {
    if (_started) {
      return;
    }
    _started = true;
    notifyListeners();
  }

  @override
  void requestFocus() => _focusNode.requestFocus();

  @override
  void dispose() {
    _focusNode.dispose();
    super.dispose();
  }

  @override
  TerminalVisibilityLease acquireVisibility() =>
      const NoopTerminalVisibilityLease();

  @override
  Future<void> restart() => ensureStarted();
}
