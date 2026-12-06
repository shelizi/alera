import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_manual_sidebar_order.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_view_prefs_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_rows.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/manual_sidebar_order_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_view_options_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:web_socket_channel/web_socket_channel.dart';

import 'support/fake_terminal_client.dart';

const _projects = [
  ProjectSummary(id: 'a', name: 'Alpha', repoPath: '/a'),
  ProjectSummary(id: 'b', name: 'Beta', repoPath: '/b'),
];
const _workspaces = [
  WorkspaceSummary(
    id: 'main',
    projectId: 'a',
    name: 'Main',
    path: '/a',
    kind: 'main',
  ),
  WorkspaceSummary(
    id: 'child',
    projectId: 'a',
    name: 'Child',
    path: '/a/child',
    parentWorkspaceId: 'main',
  ),
  WorkspaceSummary(
    id: 'other',
    projectId: 'a',
    name: 'Other',
    path: '/a/other',
  ),
  WorkspaceSummary(id: 'beta', projectId: 'b', name: 'Beta', path: '/b'),
];

final _initial = MobileViewPrefs.fromRecordJson({
  'revision': 8,
  'prefs': {
    'projectSort': 'manual',
    'workspaceSort': 'manual',
    'projectOrder': ['b', 'hidden-project', 'a'],
    'workspaceOrder': ['other', 'archived', 'child', 'main', 'beta'],
  },
});

class _PrefsClient extends FakeTerminalClient {
  MobileViewPrefs prefs = _initial;
  final updates = <MobileViewPrefs>[];

  @override
  Future<MobileViewPrefs> loadWorkbenchViewPrefs() async => prefs;

  @override
  Future<MobileViewPrefs> updateWorkbenchViewPrefs(
    MobileViewPrefs value,
  ) async {
    if (value.revision != prefs.revision) throw StateError('Revision conflict');
    updates.add(value);
    prefs = value.copyWith(revision: value.revision + 1);
    return prefs;
  }
}

void main() {
  test(
    'desktop manual settings round trip, old or malformed fields remain absent',
    () {
      expect(_initial.supportsManualOrder, isTrue);
      expect(_initial.projectSort, MobileWorkbenchSortBy.manual);
      expect(_initial.workspaceSort, MobileWorkbenchSortBy.manual);
      expect(_initial.toJson()['projectOrder'], ['b', 'hidden-project', 'a']);
      expect(_initial.copyWith(groupBy: .none).toJson()['workspaceOrder'], [
        'other',
        'archived',
        'child',
        'main',
        'beta',
      ]);
      final legacy = MobileViewPrefs.fromJson({
        'projectSort': 'unknown',
        'workspaceSort': 'manual',
      });
      expect(legacy.projectSort, MobileWorkbenchSortBy.name);
      expect(legacy.workspaceSort, MobileWorkbenchSortBy.manual);
      expect(legacy.supportsManualOrder, isFalse);
      expect(legacy.toJson().containsKey('workspaceOrder'), isFalse);
      final malformed = MobileViewPrefs.fromJson({
        'projectOrder': ['a', 'a'],
        'workspaceOrder': [],
      });
      expect(malformed.supportsManualOrder, isFalse);
      expect(malformed.toJson().containsKey('projectOrder'), isFalse);
    },
  );

  test('manual project order and workspace rank preserve tree and filter', () {
    final rows = buildMobileWorkspaceRows(
      projects: _projects,
      workspaces: _workspaces,
      prefs: _initial,
    );
    expect(
      rows.whereType<MobileProjectHeaderRow>().map((row) => row.projectId),
      ['b', 'a'],
    );
    expect(
      rows.whereType<MobileWorkspaceEntryRow>().map(
        (row) => row.entry.workspace.id,
      ),
      ['beta', 'other', 'main', 'child'],
    );
    final filtered = buildMobileWorkspaceRows(
      projects: _projects,
      workspaces: _workspaces,
      prefs: _initial.copyWith(groupBy: .none, selectedProjectIds: {'a'}),
    );
    expect(
      filtered.whereType<MobileWorkspaceEntryRow>().map(
        (row) => row.entry.workspace.id,
      ),
      ['other', 'main', 'child'],
    );
    final extra = buildMobileWorkspaceRows(
      projects: _projects,
      workspaces: [
        ..._workspaces,
        const WorkspaceSummary(
          id: 'new-z',
          projectId: 'a',
          name: 'Zebra',
          path: '/z',
        ),
        const WorkspaceSummary(
          id: 'new-a',
          projectId: 'a',
          name: 'Alpha',
          path: '/alpha',
        ),
      ],
      prefs: _initial.copyWith(groupBy: .none),
    );
    expect(
      extra.whereType<MobileWorkspaceEntryRow>().map(
        (row) => row.entry.workspace.id,
      ),
      ['other', 'main', 'child', 'beta', 'new-a', 'new-z'],
    );
  });

  test(
    'merge keeps unknown and archived slots, rejects duplicates and added IDs',
    () {
      expect(
        mergeManualSidebarOrder(
          savedOrder: ['a', 'archived', 'c'],
          originalIds: ['a', 'c', 'b'],
          orderedIds: ['b', 'c', 'a'],
        ),
        ['b', 'archived', 'c', 'a'],
      );
      for (final wrong in [
        ['a', 'a', 'b'],
        ['a', 'b', 'unknown'],
        ['a', 'b'],
      ]) {
        expect(
          () => mergeManualSidebarOrder(
            savedOrder: ['a', 'archived', 'c'],
            originalIds: ['a', 'c', 'b'],
            orderedIds: wrong,
          ),
          throwsStateError,
        );
      }
    },
  );

  test('controller saves ordered IDs by exact Host revision, rejects desktop conflict', () async {
    final client = _PrefsClient();
    addTearDown(client.dispose);
    final container = ProviderContainer(
      overrides: [
        workspaceClientProvider('h').overrideWith((ref) async => client),
      ],
    );
    addTearDown(container.dispose);
    final provider = mobileViewPrefsControllerProvider('h');
    final subscription = container.listen(provider, (_, _) {});
    addTearDown(subscription.close);
    final observed = await container.read(provider.future);
    final controller = container.read(provider.notifier);
    await controller.saveManualOrder(
      projects: true,
      observed: observed,
      originalIds: ['b', 'a'],
      orderedIds: ['a', 'b'],
    );
    expect(client.prefs.projectOrder, ['a', 'hidden-project', 'b']);
    expect(client.prefs.workspaceOrder, observed.workspaceOrder);
    expect(client.prefs.revision, 9);
    await expectLater(
      controller.saveManualOrder(
        projects: false,
        observed: observed,
        originalIds: ['other', 'child', 'main', 'beta'],
        orderedIds: ['beta', 'main', 'other', 'child'],
      ),
      throwsStateError,
    );
    expect(client.updates, hasLength(1));
  });

  testWidgets(
    'View Options opens both order editors and saves a manual change',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = _PrefsClient();
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('h').overrideWith((ref) async => client),
          ],
          child: MaterialApp(
            home: Consumer(
              builder: (context, ref, _) => Scaffold(
                body: TextButton(
                  onPressed: () => showWorkspaceViewOptionsSheet(
                    context,
                    ref,
                    hostId: 'h',
                    data: const WorkspaceListData(
                      workspaces: _workspaces,
                      projects: _projects,
                      supportsMutations: true,
                      tags: [],
                      activity: {},
                      confirmWorkspaceRemoval: true,
                      agentPresence: [],
                    ),
                  ),
                  child: const Text('Options'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Options'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Edit Project Order'));
      await tester.tap(find.text('Edit Project Order'));
      await tester.pumpAndSettle();
      expect(find.byType(ManualSidebarOrderScreen), findsOneWidget);
      expect(
        tester.getTopLeft(find.text('Beta')).dy,
        lessThan(tester.getTopLeft(find.text('Alpha')).dy),
      );
      await tester.tap(find.byTooltip('Move Alpha up'));
      await tester.pumpAndSettle();
      expect(
        tester.getTopLeft(find.text('Alpha')).dy,
        lessThan(tester.getTopLeft(find.text('Beta')).dy),
      );
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(client.prefs.projectOrder, ['a', 'hidden-project', 'b']);
      expect(find.byType(ManualSidebarOrderScreen), findsNothing);
      await tester.ensureVisible(find.text('Edit Workspace Order'));
      await tester.tap(find.text('Edit Workspace Order'));
      await tester.pumpAndSettle();
      expect(find.text('Workspace Order'), findsOneWidget);
      await tester.tap(find.byTooltip('Move Other down'));
      await tester.pumpAndSettle();
      // Concurrent desktop revision changes while the editor is still open.
      client.prefs = client.prefs.copyWith(revision: client.prefs.revision + 1);
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Order not confirmed'), findsOneWidget);
      expect(client.updates, hasLength(1));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('dragging reorders a draft without writing until Save', (
    tester,
  ) async {
    List<String>? saved;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: TextButton(
              onPressed: () => Navigator.push<void>(
                context,
                MaterialPageRoute(
                  builder: (_) => ManualSidebarOrderScreen(
                    title: 'Project Order',
                    items: const [
                      (id: 'a', name: 'Alpha', subtitle: '/a'),
                      (id: 'b', name: 'Beta', subtitle: '/b'),
                      (id: 'c', name: 'Gamma', subtitle: '/c'),
                    ],
                    onSave: (ids) async => saved = ids,
                  ),
                ),
              ),
              child: const Text('Open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    final handles = find.byType(ReorderableDragStartListener);
    final start = tester.getCenter(handles.first);
    final end = tester.getCenter(handles.last);
    final drag = await tester.startGesture(start);
    await tester.pump(const Duration(milliseconds: 100));
    await drag.moveTo(end + const Offset(0, 28));
    await tester.pump(const Duration(milliseconds: 400));
    await drag.up();
    await tester.pumpAndSettle();
    expect(saved, isNull);
    expect(
      tester.getTopLeft(find.text('Alpha')).dy,
      greaterThan(tester.getTopLeft(find.text('Beta')).dy),
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(saved, ['b', 'a', 'c']);
    expect(tester.takeException(), isNull);
  });

  for (final matching in [false, true]) {
    test('timeout recovery checks exact ordered arrays ($matching)', () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      var updates = 0;
      var reads = 0;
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
          final request = jsonDecode(raw as String) as Map<String, Object?>;
          final type = request['type'];
          if (type == 'workbenchViewPrefs.update') {
            updates++;
            // Deliberately drop the reply, then return committed or conflicting order.
            return;
          }
          final payload = type == 'mobile.hello'
              ? {
                  'runtimeCapabilities': [
                    'mobileWorkspaceSidebarParityV1',
                    'workspaceSectionsV1',
                  ],
                }
              : type == 'workbenchViewPrefs.get'
              ? <String, Object?>{
                  'revision': 8 + reads++,
                  'prefs': _initial.toJson()
                    ..['projectOrder'] = reads == 1 || !matching
                        ? ['b', 'hidden-project', 'a']
                        : ['a', 'hidden-project', 'b'],
                }
              : <String, Object?>{};
          socket.add(
            jsonEncode({'id': request['id'], 'ok': true, 'payload': payload}),
          );
        });
      });
      final channel = WebSocketChannel.connect(
        Uri.parse('ws://${server.address.address}:${server.port}'),
      );
      await channel.ready;
      final client = MobileRuntimeClient.forTesting(
        channel,
        requestTimeout: const Duration(milliseconds: 150),
      );
      addTearDown(client.dispose);
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      final observed = await client.loadWorkbenchViewPrefs();
      final next = observed.copyWith(
        projectOrder: ['a', 'hidden-project', 'b'],
      );
      if (matching) {
        expect(
          (await client.updateWorkbenchViewPrefs(next)).projectOrder,
          next.projectOrder,
        );
      } else {
        await expectLater(
          client.updateWorkbenchViewPrefs(next),
          throwsA(isA<TimeoutException>()),
        );
      }
      expect(updates, 1);
      expect(reads, 2);
    });
  }
}
