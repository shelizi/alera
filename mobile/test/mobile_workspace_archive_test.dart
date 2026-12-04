import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/archived_workspaces_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

WorkspaceSummary _workspace(
  String id, {
  bool archived = false,
  bool main = false,
}) => WorkspaceSummary(
  id: id,
  projectId: 'p',
  name: id,
  path: '/repo/$id',
  branch: 'feature/$id',
  kind: main ? 'main' : 'linked',
  archivedAt: archived ? DateTime.utc(2026, 12, 1) : null,
);

class _ArchiveClient extends FakeTerminalClient
    implements MobileWorkspaceArchiveClient {
  @override
  bool get supportsWorkspaceArchive => true;
  final items = [
    _workspace('Alpha', archived: true),
    _workspace('Beta', archived: true),
    _workspace('Main', main: true),
  ];
  @override
  Future<List<WorkspaceSummary>> listWorkspaces() async => List.of(items);
  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async =>
      WorkspaceSidebarSnapshot(
        projects: const [
          ProjectSummary(id: 'p', name: 'Project', repoPath: '/repo'),
        ],
        workspaces: List.of(items),
        tags: const [],
        activity: const {},
        viewPrefs: const MobileViewPrefs(),
        confirmWorkspaceRemoval: true,
      );
  @override
  Future<void> archiveWorkspace(String id) async {
    calls.add('archive $id');
    final index = items.indexWhere((item) => item.id == id);
    items[index] = _workspace(id, archived: true);
    emitEvent('workspacesChanged');
  }

  @override
  Future<WorkspaceSummary> restoreWorkspace(String id) async {
    calls.add('restore $id');
    final index = items.indexWhere((item) => item.id == id);
    items[index] = _workspace(id);
    emitEvent('workspacesChanged');
    return items[index];
  }
}

void main() {
  testWidgets('search archived workspaces and restore exact selected item', (
    tester,
  ) async {
    final client = _ArchiveClient();
    addTearDown(client.dispose);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          workspaceClientProvider('host').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: ArchivedWorkspacesScreen(hostId: 'host'),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('2 of 2 archived workspaces'), findsOneWidget);
    expect(find.text('Main'), findsNothing);
    await tester.enterText(find.byType(TextField), 'project alpha');
    await tester.pumpAndSettle();
    expect(find.text('1 of 2 archived workspaces'), findsOneWidget);
    expect(find.text('Beta'), findsNothing);
    await tester.tap(find.text('Restore'));
    await tester.pumpAndSettle();
    expect(client.calls, contains('restore Alpha'));
    expect(find.text('0 of 1 archived workspaces'), findsOneWidget);
    expect(client.items.first.isArchived, false);
    expect(client.items.first.branch, 'feature/Alpha');
  });

  test(
    'controller rejects main archive and skips duplicate mutation',
    () async {
      final client = _ArchiveClient();
      addTearDown(client.dispose);
      final container = ProviderContainer(
        overrides: [
          workspaceClientProvider('host').overrideWith((ref) async => client),
        ],
      );
      addTearDown(container.dispose);
      final provider = workspaceListControllerProvider('host');
      final subscription = container.listen(
        provider,
        (_, _) {},
        fireImmediately: true,
      );
      addTearDown(subscription.close);
      await container.read(provider.future);
      final controller = container.read(provider.notifier);
      await expectLater(
        controller.archiveWorkspace(client.items.last),
        throwsStateError,
      );
      await controller.archiveWorkspace(client.items.first);
      expect(
        client.calls.where((call) => call.startsWith('archive ')),
        isEmpty,
      );
      final restored = await controller.restoreWorkspace(client.items.first);
      await controller.archiveWorkspace(restored);
      expect(client.calls.where((call) => call.startsWith('archive ')), [
        'archive Alpha',
      ]);
      expect(client.items.first.isArchived, true);
    },
  );

  for (final supported in [false, true]) {
    test(
      'archive RPC capability and exact acknowledgement ($supported)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        var wrong = false;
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
              'workspace.archive',
              'workspace.setArchived',
            }.contains(msg['type'])) {
              return;
            }
            requests.add(msg);
            final response = switch (msg['type']) {
              'mobile.hello' => {
                'runtimeCapabilities': [
                  if (supported) mobileWorkspaceArchiveCapability,
                ],
              },
              'workspace.archive' => {
                'workspaceId': wrong ? 'other' : 'w',
                'archived': true,
              },
              'workspace.setArchived' => {
                'id': wrong ? 'other' : 'w',
                'projectId': 'p',
                'name': 'Workspace',
                'path': '/repo',
                'status': 'active',
              },
              _ => <String, Object?>{},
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
        if (!supported) {
          final count = requests.length;
          await expectLater(
            client.archiveWorkspace('w'),
            throwsUnsupportedError,
          );
          await expectLater(
            client.restoreWorkspace('w'),
            throwsUnsupportedError,
          );
          expect(requests, hasLength(count));
          return;
        }
        wrong = true;
        await expectLater(client.archiveWorkspace('w'), throwsStateError);
        await expectLater(client.restoreWorkspace('w'), throwsStateError);
        wrong = false;
        await client.archiveWorkspace('w');
        expect(requests.last['payload'], {'workspaceId': 'w'});
        final restored = await client.restoreWorkspace('w');
        expect(restored.id, 'w');
        expect(restored.isArchived, false);
        expect(requests.last['payload'], {'id': 'w', 'archived': false});
      },
    );
  }
}
