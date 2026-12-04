import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_branch_switch.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

const _observed = WorkspaceSummary(
  id: 'w',
  projectId: 'p',
  name: 'Current',
  path: '/repo/current',
  branch: 'main',
  kind: 'main',
);

class _SwitchClient extends FakeTerminalClient
    implements MobileWorkspaceBranchSwitchClient {
  WorkspaceSummary current = _observed;
  @override
  bool get supportsWorkspaceBranchSwitch => true;

  @override
  Future<List<WorkspaceSummary>> listWorkspaces() async => [
    current,
    const WorkspaceSummary(
      id: 'busy',
      projectId: 'p',
      name: 'Busy workspace',
      path: '/repo/busy',
      branch: 'busy',
      kind: 'linked',
    ),
    WorkspaceSummary(
      id: 'saved',
      projectId: 'p',
      name: 'Saved workspace',
      path: '/repo/saved',
      branch: 'saved',
      kind: 'linked',
      archivedAt: DateTime.utc(2026, 12, 1),
    ),
  ];

  @override
  Future<ProjectBranches> listBranches(String projectId) async =>
      const ProjectBranches(
        projectId: 'p',
        branches: ['main', 'next', 'busy', 'saved', 'origin/next'],
        localBranches: ['main', 'next', 'busy', 'saved'],
      );

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async =>
      WorkspaceSidebarSnapshot(
        projects: const [
          ProjectSummary(id: 'p', name: 'Project', repoPath: '/repo'),
        ],
        workspaces: await listWorkspaces(),
        tags: const [],
        activity: const {},
        viewPrefs: const MobileViewPrefs(),
        confirmWorkspaceRemoval: true,
      );

  @override
  Future<WorkspaceSummary> switchWorkspaceBranch(
    WorkspaceSummary observed,
    String branch,
  ) async {
    calls.add('switch ${observed.id} ${observed.branch} $branch');
    expect(observed.id, current.id);
    expect(observed.branch, current.branch);
    current = WorkspaceSummary(
      id: current.id,
      projectId: current.projectId,
      name: current.name,
      path: current.path,
      branch: branch,
      kind: current.kind,
    );
    emitEvent('workspacesChanged');
    return current;
  }
}

void main() {
  testWidgets(
    'in-place selector disables occupied and archived branches and confirms exact switch',
    (tester) async {
      final client = _SwitchClient();
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('host').overrideWith((ref) async => client),
          ],
          child: MaterialApp(
            home: Consumer(
              builder: (context, ref, _) => Scaffold(
                body: TextButton(
                  onPressed: () => showSwitchWorkspaceBranch(
                    context,
                    ref,
                    hostId: 'host',
                    workspace: _observed,
                  ),
                  child: const Text('Choose branch'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Choose branch'));
      await tester.pumpAndSettle();
      expect(find.text('Switch Branch in Place'), findsOneWidget);
      expect(find.text('In use: Busy workspace'), findsOneWidget);
      expect(find.text('In use: Saved workspace (archived)'), findsOneWidget);
      for (final branch in ['main', 'busy', 'saved']) {
        expect(
          tester.widget<ListTile>(find.byKey(ValueKey('branch-$branch'))).onTap,
          isNull,
        );
      }
      expect(find.text('origin/next'), findsNothing);
      await tester.tap(find.byKey(const ValueKey('branch-next')));
      await tester.pumpAndSettle();
      expect(client.calls.where((call) => call.startsWith('switch ')), isEmpty);
      await tester.tap(find.text('Switch').last);
      await tester.pumpAndSettle();
      expect(client.calls.where((call) => call.startsWith('switch ')), [
        'switch w main next',
      ]);
      expect(client.current.id, 'w');
      expect(client.current.path, _observed.path);
      expect(client.current.branch, 'next');
      expect(find.text('Switched to next'), findsOneWidget);
    },
  );

  for (final supported in [false, true]) {
    test(
      'branch-switch RPC requires capability and exact observed identity ($supported)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        String? wrongField;
        addTearDown(() async {
          for (final socket in sockets) {
            await socket.close();
          }
          await server.close(force: true);
        });
        server.listen((request) async {
          final socket = await WebSocketTransformer.upgrade(request);
          sockets.add(socket);
          socket.listen((raw) {
            final msg = jsonDecode(raw as String) as Map<String, Object?>;
            if (!const {
              'mobile.hello',
              'mobile.workspace.switchBranch',
            }.contains(msg['type'])) {
              return;
            }
            requests.add(msg);
            final response = msg['type'] == 'mobile.hello'
                ? <String, Object?>{
                    'runtimeCapabilities': [
                      if (supported) mobileWorkspaceBranchSwitchCapability,
                    ],
                  }
                : <String, Object?>{
                    'id': 'w',
                    'projectId': 'p',
                    'name': 'Current',
                    'path': '/repo/current',
                    'branch': 'next',
                    'kind': 'main',
                    'status': 'active',
                    ?wrongField: 'other',
                  };
            socket.add(
              jsonEncode({'id': msg['id'], 'ok': true, 'payload': response}),
            );
          });
        });
        final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}',
        );
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'phone', deviceToken: 'token');
        expect(client.supportsWorkspaceBranchSwitch, supported);
        if (!supported) {
          final count = requests.length;
          await expectLater(
            client.switchWorkspaceBranch(_observed, 'next'),
            throwsUnsupportedError,
          );
          expect(requests, hasLength(count));
          return;
        }
        for (final field in ['id', 'projectId', 'path', 'branch', 'status']) {
          wrongField = field;
          await expectLater(
            client.switchWorkspaceBranch(_observed, 'next'),
            throwsStateError,
          );
        }
        wrongField = null;
        final result = await client.switchWorkspaceBranch(_observed, 'next');
        expect(result.branch, 'next');
        expect(result.path, _observed.path);
        expect(requests.last['payload'], {
          'id': 'w',
          'branch': 'next',
          'expectedProjectId': 'p',
          'expectedPath': '/repo/current',
          'expectedBranch': 'main',
        });
      },
    );
  }
}
