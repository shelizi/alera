import 'dart:async';

import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/projects/application/project_sleep_batch.dart';
import 'package:alera_mobile/src/features/projects/application/projects_controller.dart';
import 'package:alera_mobile/src/features/projects/presentation/projects_screen.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

const _projects = [
  ProjectSummary(id: 'a', name: 'Alpha project', repoPath: '/repo/alpha'),
  ProjectSummary(id: 'b', name: 'Beta project', repoPath: '/repo/beta'),
  ProjectSummary(id: 'c', name: 'Gamma project', repoPath: '/repo/gamma'),
];

WorkspaceSummary _workspace(
  String id,
  String project, {
  bool archived = false,
}) => WorkspaceSummary(
  id: id,
  projectId: project,
  name: id,
  path: '/repo/$id',
  archivedAt: archived ? DateTime.utc(2026) : null,
);

class _Client extends FakeTerminalClient {
  List<WorkspaceSummary> workspaces = [
    _workspace('a-main', 'a'),
    _workspace('a-feature', 'a'),
    _workspace('b-main', 'b'),
    _workspace('c-main', 'c'),
    _workspace('archived', 'a', archived: true),
  ];
  final sleeps = <String>[];
  String? failAt;
  Completer<void>? pending;

  @override
  Future<List<WorkspaceSummary>> listWorkspaces() async => List.of(workspaces);

  @override
  Future<void> sleepWorkspace(String workspaceId) async {
    sleeps.add(workspaceId);
    if (workspaceId == failAt) throw StateError('not confirmed');
    if (pending case final pending?) await pending.future;
  }
}

class _Projects extends ProjectsController {
  @override
  Future<ProjectManagementSnapshot> build(String hostId) async =>
      const ProjectManagementSnapshot(
        projects: _projects,
        cloneJobs: [],
        supported: true,
      );
}

Future<void> _mount(WidgetTester tester, _Client client) async {
  tester.view.physicalSize = const Size(320, 640);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(client.dispose);
  final host = PairedHostProfile(
    id: 'host',
    displayName: 'Host',
    endpoint: 'ws://127.0.0.1:6768',
    runtimeId: 'host',
    deviceId: 'phone',
    pairedAt: DateTime.utc(2026),
  );
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        projectsControllerProvider.overrideWith2((_) => _Projects()),
        workspaceClientProvider('host').overrideWith((ref) async => client),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: ProjectsScreen(host: host),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  test('batch preview excludes unrelated and archived workspaces, then stops on first unconfirmed sleep', () async {
    final client = _Client()..failAt = 'a-feature';
    addTearDown(client.dispose);
    final plan = await previewProjectSleep(client, {'a', 'b'});
    expect(plan.targets.map((workspace) => workspace.id), [
      'a-main',
      'a-feature',
      'b-main',
    ]);
    final progress = <int>[];
    final result = await executeProjectSleep(
      client,
      plan,
      onProgress: (confirmed, total) => progress.add(confirmed),
    );
    expect(client.sleeps, ['a-main', 'a-feature']);
    expect(progress, [1]);
    expect(result, (confirmed: 1, total: 3, unconfirmedWorkspace: 'a-feature'));
  });

  test(
    'new or moved workspace after confirmation requires a new preview',
    () async {
      final client = _Client();
      addTearDown(client.dispose);
      final plan = await previewProjectSleep(client, {'a'});
      client.workspaces.add(_workspace('new', 'a'));
      await expectLater(
        executeProjectSleep(client, plan, onProgress: (_, _) {}),
        throwsStateError,
      );
      expect(client.sleeps, isEmpty);
    },
  );

  testWidgets(
    'search, long-press selection, select visible and confirmed batch work on narrow phone',
    (tester) async {
      final client = _Client();
      await _mount(tester, client);
      expect(find.byTooltip('Project Setup'), findsNWidgets(3));
      await tester.longPress(find.text('Alpha project'));
      await tester.pumpAndSettle();
      expect(find.text('1 selected'), findsOneWidget);
      await tester.enterText(find.byType(TextField), 'beta');
      await tester.pumpAndSettle();
      expect(find.text('Alpha project'), findsNothing);
      await tester.tap(find.byTooltip('Select visible projects'));
      await tester.pumpAndSettle();
      expect(find.text('2 selected'), findsOneWidget);
      expect(find.text('Sleep 2 selected'), findsOneWidget);
      await tester.tap(find.text('Sleep 2 selected'));
      await tester.pumpAndSettle();
      expect(find.text('Sleep 2 Projects?'), findsOneWidget);
      expect(find.textContaining('3 active workspaces'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(client.sleeps, isEmpty);
      await tester.tap(find.text('Sleep 2 selected'));
      await tester.pumpAndSettle();
      client.pending = Completer<void>();
      await tester.tap(find.text('Sleep All'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(client.sleeps, ['a-main']);
      expect(find.text('Sleeping 0 / 3'), findsOneWidget);
      client.pending!.complete();
      await tester.pumpAndSettle();
      expect(client.sleeps, ['a-main', 'a-feature', 'b-main']);
      expect(find.text('3 workspaces slept'), findsOneWidget);
      expect(find.byTooltip('Select projects'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('selection exit clears choices without changing any workspace', (
    tester,
  ) async {
    final client = _Client();
    await _mount(tester, client);
    await tester.tap(find.byTooltip('Select projects'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Select visible projects'));
    await tester.pumpAndSettle();
    expect(find.text('3 selected'), findsOneWidget);
    await tester.tap(find.byTooltip('Exit selection'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Select projects'));
    await tester.pumpAndSettle();
    expect(find.text('0 selected'), findsOneWidget);
    expect(client.sleeps, isEmpty);
  });
}
