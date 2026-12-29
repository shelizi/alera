import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/application/management_dock_choice_store.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_chat_tabs.dart';
import 'package:alera/src/features/management_agent/presentation/management_chat_platform.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../widget/workspace_git_history_surface_test_harness.dart';

final _now = DateTime.utc(2026, 12, 29);

Workspace _workspace(String id, String name, String branch) => Workspace(
  id: id,
  projectId: 'project-1',
  name: name,
  path: '/tmp/$id',
  branch: branch,
  createdAt: _now,
  updatedAt: _now,
  kind: .main,
  status: .active,
);

final class _Tabs implements ManagementBotTabsRepository {
  @override
  Future<ManagementBotTabsRecord> load() async =>
      (tabs: const <ManagementBotTab>[], activeId: null);
  @override
  Future<void> save(ManagementBotTabsRecord record) async {}
}

final class _Choice implements ManagementDockChoiceRepository {
  @override
  Future<String?> load() async => null;
  @override
  Future<void> save(String? sessionId) async {}
}

final class _Host implements RuntimeHostClient {
  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async => switch (type) {
    'managementAgent.rooms' => {
      'rooms': [
        {'projectId': 'project-1', 'name': 'Alera'},
      ],
    },
    'managementAgent.roomMessages' => {
      'messages': <Object?>[],
      'hasMore': false,
      'assignments': <Object?>[],
      'chats': <Object?>[],
    },
    _ => {'items': <Object?>[], 'hasMore': false},
  };
}

class _Workbench extends GitHistorySurfaceTestWorkbenchController {
  _Workbench(super.state);
  void go(WorkbenchState state) => this.state = state;
  final opened = <String>[];

  @override
  Future<WorkspaceTabRecord> openFileTab({
    required Workspace workspace,
    required String relativePath,
    String? targetGroupId,
    bool preview = false,
  }) async {
    opened.add('${workspace.id}/$relativePath');
    return WorkspaceTabRecord(
      id: 'tab',
      workspaceId: workspace.id,
      kind: .editor,
      title: relativePath,
      createdAt: _now,
      updatedAt: _now,
    );
  }
}

void main() {
  testWidgets('the chat page follows the worktree that is open', (
    tester,
  ) async {
    tester.view
      ..physicalSize = const Size(1200, 700)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final project = gitHistoryProject();
    WorkbenchState at(String? workspace) => WorkbenchState(
      projects: [project],
      workspacesByProject: {
        project.id: [
          _workspace('one', 'main', 'main'),
          _workspace(
            'two',
            'chat-worktree-review-20261229',
            'feat/chat-worktree-review-20261229',
          ),
        ],
      },
      activeProjectId: project.id,
      activeWorkspaceId: workspace,
      bootstrapped: true,
    );
    final workbench = _Workbench(at('two'));
    final container = ProviderContainer(
      overrides: [
        workbenchControllerProvider.overrideWith(() => workbench),
        runtimeHostClientProvider.overrideWithValue(_Host()),
        managementBotTabsRepositoryProvider.overrideWithValue(_Tabs()),
        managementDockChoiceRepositoryProvider.overrideWithValue(_Choice()),
      ],
    );
    addTearDown(container.dispose);
    container.read(managementBotTabsProvider.notifier).showChat();
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          theme: buildAleraDarkTheme(),
          home: const Scaffold(body: ManagementBotChatPage()),
        ),
      ),
    );
    Future<void> settle() async {
      for (var i = 0; i < 8; i++) {
        await tester.pump(const Duration(milliseconds: 50));
      }
    }

    await settle();
    expect(
      find.text('${project.name} › chat-worktree-review-20261229'),
      findsOneWidget,
    );
    // shot: title-classic-wide
    tester.view.physicalSize = const Size(420, 700);
    await settle();
    expect(tester.takeException(), isNull);
    // shot: title-classic-narrow

    workbench.go(at('one'));
    await tester.pump();
    expect(find.text('${project.name} › main'), findsOneWidget);
    workbench.go(const WorkbenchState(bootstrapped: true));
    await tester.pump();
    expect(find.byKey(const Key('management-open-place')), findsNothing);
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 10));
  });

  test('a link opens the editor of the open worktree at its line', () async {
    final project = gitHistoryProject();
    final workbench = _Workbench(const WorkbenchState());
    final state = WorkbenchState(
      projects: [project],
      workspacesByProject: {
        project.id: [
          _workspace('one', 'main', 'main'),
          _workspace('two', 'two', 'two'),
        ],
      },
      activeProjectId: project.id,
      activeWorkspaceId: 'one',
      bootstrapped: true,
    );
    final editors = EditorSessionRegistry();
    addTearDown(editors.dispose);
    Future<bool> open(String path) => openManagementWorkspaceFile(
      workbench,
      state,
      path,
      stay: true,
      line: 12,
      editors: editors,
    );
    // The other one would switch the worktree.
    expect(await open('/tmp/two/a.dart'), isFalse);
    expect(workbench.opened, isEmpty);
    expect(await open('/tmp/one/a.dart'), isTrue);
    expect(workbench.opened, ['one/a.dart']);
    expect(editors.takePendingReveal('tab')?.line, 12);
  });
}
