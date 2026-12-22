import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/management_agent/application/management_bot_navigation.dart';
import 'package:alera/src/features/management_agent/application/management_bot_worktree.dart';
import 'package:alera/src/features/management_agent/application/management_bots_store.dart';
import 'package:alera/src/features/management_agent/presentation/management_bots_pane.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/presentation/project_workbench_sidebar.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const botId = '00000000-0000-4000-8000-000000000001';
const oldId = '00000000-0000-4000-8000-000000000011';
const otherId = '00000000-0000-4000-8000-000000000012';
const bot = ManagementBot(
  id: botId,
  name: 'Release helper',
  purpose: 'Local note',
  sessionIds: [oldId],
);

final class _MemoryStore implements ManagementBotsRepository {
  List<ManagementBot> bots = [bot];
  @override
  Future<List<ManagementBot>> load() async => bots;
  @override
  Future<void> save(List<ManagementBot> bots) async {
    this.bots = List.of(bots);
  }
}

final class _Host implements RuntimeHostClient {
  final requests = <String>[];
  final records = <Map<String, Object?>>[
    {'id': oldId, 'title': 'Existing', 'provider': 'codex'},
    {'id': otherId, 'title': 'Unlinked', 'provider': 'claude'},
  ];
  Map<String, Object?>? created;
  bool failNextCreate = false;
  bool persistOnFailedCreate = false;

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    requests.add(type);
    switch (type) {
      case 'managementAgent.sessions':
        return {
          'items': [
            for (final row in records) {'record': row},
          ],
        };
      case 'managementAgent.providers':
        return {
          'items': [
            {'provider': 'codex', 'available': true},
          ],
        };
      case 'managementAgent.createSession':
        created = Map.of(payload);
        final row = {
          'id': payload['managementSessionId'],
          'provider': payload['provider'],
          'title': payload['title'],
        };
        if (failNextCreate) {
          failNextCreate = false;
          if (persistOnFailedCreate) {
            persistOnFailedCreate = false;
            records.add(row);
          }
          throw StateError('Simulated create timeout');
        }
        records.add(row);
        return {'record': row};
      default:
        throw StateError('Unexpected Host call: $type');
    }
  }
}

final _date = DateTime.utc(2026);
final _first = _choice('project-a', 'tree-a', '/first');
final _second = _choice('project-b', 'tree-b', '/second');

ManagementBotWorktreeChoice _choice(String projectId, String id, String path) =>
    (
      project: Project(
        id: projectId,
        name: 'Duplicate Project',
        repoPath: path,
        createdAt: _date,
        updatedAt: _date,
      ),
      workspace: Workspace(
        id: id,
        projectId: projectId,
        name: 'Same Worktree',
        path: path,
        createdAt: _date,
        updatedAt: _date,
        kind: WorkspaceKind.linked,
        status: WorkspaceStatus.active,
        instanceId: 'instance-$id',
      ),
    );

class _SidebarController extends WorkbenchController {
  @override
  WorkbenchState build() => WorkbenchState(
    bootstrapped: true,
    projects: [_first.project],
    workspacesByProject: {
      _first.project.id: [_first.workspace],
    },
    viewPrefs: WorkbenchViewPrefs.defaults.copyWith(sidebarWidth: 240),
  );
}

void main() {
  testWidgets(
    'stacked Classic sidebar keeps Projects visible while using Bots',
    (tester) async {
      tester.view.physicalSize = const Size(360, 475);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final host = _Host();
      final store = _MemoryStore()
        ..bots = [
          bot.copyWith(sessionIds: [oldId, otherId]),
        ];
      final navigation = ManagementBotNavigation();
      addTearDown(navigation.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            runtimeHostClientProvider.overrideWithValue(host),
            workbenchControllerProvider.overrideWith(_SidebarController.new),
          ],
          child: MaterialApp(
            home: Scaffold(
              body: Align(
                alignment: Alignment.topLeft,
                child: ProjectWorkbenchSidebar(
                  botsStore: store,
                  botNavigation: navigation,
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final bots = find.byKey(const Key('sidebar-bots-section'));
      final projects = find.byKey(const Key('sidebar-projects-section'));
      final tree = find.text('Duplicate Project');
      final row = find.byKey(const ValueKey('management-bot-$botId'));
      final toggle = find.byKey(const Key('sidebar-bots-collapse'));

      expect(bots, findsOneWidget);
      expect(projects, findsOneWidget);
      expect(tree, findsOneWidget);
      expect(row, findsOneWidget);
      expect(
        tester.getTopLeft(bots).dy,
        lessThan(tester.getTopLeft(projects).dy),
      );
      expect(navigation.value, isNull);

      await tester.tap(toggle);
      await tester.pumpAndSettle();
      expect(row, findsNothing);
      expect(projects, findsOneWidget);
      expect(tree, findsOneWidget);

      // The + action remains available while the section is collapsed.
      await tester.tap(find.byKey(const Key('management-bot-add')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('management-bot-name')), findsOneWidget);
      await tester.enterText(
        find.byKey(const Key('management-bot-name')),
        'Task helper',
      );
      await tester.pump();
      await tester.tap(find.text('Save Bot'));
      await tester.pumpAndSettle();
      expect(
        store.bots.map((profile) => profile.name),
        contains('Task helper'),
      );
      expect(projects, findsOneWidget);
      expect(tree, findsOneWidget);

      await tester.tap(row);
      await tester.pumpAndSettle();
      final opened = navigation.value;
      expect(opened?.sessionId, oldId);
      expect(opened?.host, same(host));

      // Another valid conversation exists but cannot be substituted for Home.
      host.records.removeWhere((record) => record['id'] == oldId);
      await tester.tap(row);
      await tester.pumpAndSettle();
      expect(navigation.value, same(opened));
      expect(find.text('Home session is not available.'), findsOneWidget);
      expect(tree, findsOneWidget);
      expect(
        host.requests.where((type) => type.startsWith('managementAgent.')),
        everyElement('managementAgent.sessions'),
      );
      expect(tester.takeException(), isNull);
    },
  );

  test(
    'bookmarks resolve by project, workspace, host and instance, not name',
    () {
      final a = _first;
      final b = _second;
      final target = ManagementBotWorktree.fromWorkspace(b.workspace);
      final state = WorkbenchState(
        bootstrapped: true,
        projects: [a.project, b.project],
        workspacesByProject: {
          a.project.id: [a.workspace],
          b.project.id: [b.workspace],
        },
        activeProjectId: a.project.id,
        activeWorkspaceId: a.workspace.id,
      );
      expect(
        resolveManagementBotWorktree(
          managementBotWorktreeChoices(state),
          target,
        ),
        b,
      );
      final replaced = b.workspace.copyWith(instanceId: 'new-instance');
      final archived = b.workspace.copyWith(archivedAt: _date);
      for (final workspace in [
        replaced,
        archived,
        b.workspace.copyWith(status: WorkspaceStatus.removed),
        b.workspace.copyWith(hostId: 'another-host'),
      ]) {
        final changed = state.copyWith(
          workspacesByProject: {
            a.project.id: [a.workspace],
            b.project.id: [workspace],
          },
        );
        expect(
          resolveManagementBotWorktree(
            managementBotWorktreeChoices(changed),
            target,
          ),
          isNull,
        );
      }
      expect(resolveManagementBotWorktree([a], target), isNull);
      expect(
        managementBotWorktreeChoices(state.copyWith(bootstrapped: false)),
        isEmpty,
      );
      final ambiguous = state.copyWith(
        workspacesByProject: {
          a.project.id: [a.workspace, b.workspace],
          b.project.id: [b.workspace],
        },
      );
      expect(
        resolveManagementBotWorktree(
          managementBotWorktreeChoices(ambiguous),
          target,
        ),
        isNull,
      );
    },
  );

  test(
    'existing v1 profiles load without bookmarks and reject unattached targets',
    () {
      final target = ManagementBotWorktree.fromWorkspace(_second.workspace);
      expect(ManagementBot.fromJson(bot.toJson()).worktreesBySession, isEmpty);
      final raw = {
        ...bot.toJson(),
        'worktreesBySession': {otherId: target.toJson()},
      };
      expect(() => ManagementBot.fromJson(raw), throwsFormatException);
      expect(
        () => ManagementBot.fromJson({
          ...raw,
          'worktreesBySession': {
            oldId: {'path': '/other'},
          },
        }),
        throwsFormatException,
      );
    },
  );

  test(
    'local metadata survives reopen and archive, isolated per Host',
    () async {
      final temp = await Directory.systemTemp.createTemp('alera-bots-test');
      addTearDown(() => temp.delete(recursive: true));
      final hostA = Directory('${temp.path}/a');
      final hostB = Directory('${temp.path}/b');
      final store = ManagementBotsStore(() async => hostA);
      expect(await store.load(), isEmpty);
      final target = ManagementBotWorktree.fromWorkspace(_second.workspace);
      final saved = bot.copyWith(worktreesBySession: {oldId: target});
      await store.save([saved]);
      final reopened = ManagementBotsStore(() async => hostA);
      expect((await reopened.load()).single.toJson(), saved.toJson());
      expect(
        (await reopened.load()).single.worktreesBySession[oldId]!.matches(
          _second.workspace,
        ),
        isTrue,
      );
      final archived = saved.copyWith(archived: true, purpose: 'Changed');
      await reopened.save([archived]);
      expect((await store.load()).single.toJson(), archived.toJson());
      expect(await ManagementBotsStore(() async => hostB).load(), isEmpty);
    },
  );

  test('the same Host conversation cannot be linked to two Bots', () {
    const duplicate = ManagementBot(
      id: '00000000-0000-4000-8000-000000000002',
      name: 'Other Bot',
      purpose: '',
      sessionIds: [oldId],
    );
    expect(
      () => ManagementBotsStore.decode(
        jsonEncode({
          'version': 1,
          'bots': [bot.toJson(), duplicate.toJson()],
        }),
      ),
      throwsFormatException,
    );
  });

  testWidgets('Bots links, opens and creates exact stopped Host sessions', (
    tester,
  ) async {
    final host = _Host();
    final store = _MemoryStore();
    final navigation = ManagementBotNavigation();
    final container = ProviderContainer(
      overrides: [runtimeHostClientProvider.overrideWithValue(host)],
    );
    addTearDown(container.dispose);
    addTearDown(navigation.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          home: Scaffold(
            body: ManagementBotsPane(store: store, navigation: navigation),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Existing'));
    await tester.pump();
    final original = navigation.value;
    expect(original?.sessionId, oldId);
    expect(original?.host, same(host));

    await tester.tap(find.text('Link Existing Session'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Unlinked'));
    await tester.pumpAndSettle();
    expect(store.bots.single.sessionIds, [oldId, otherId]);

    await tester.tap(find.byKey(const Key('management-bot-new-session')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('management-bot-session-provider')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('codex').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Create Session'));
    await tester.pumpAndSettle();

    expect(host.created!['mcpEnabled'], false);
    final newId = host.created!['managementSessionId'];
    expect(store.bots.single.sessionIds, [oldId, otherId, newId]);
    expect(navigation.value?.sessionId, newId);
    expect(host.requests, [
      'managementAgent.sessions',
      'managementAgent.sessions',
      'managementAgent.providers',
      'managementAgent.createSession',
    ]);
  });

  testWidgets(
    'explicit bookmark persists; opening uses the exact worktree or stops',
    (tester) async {
      final host = _Host();
      final store = _MemoryStore();
      final navigation = ManagementBotNavigation();
      final container = ProviderContainer(
        overrides: [runtimeHostClientProvider.overrideWithValue(host)],
      );
      addTearDown(container.dispose);
      addTearDown(navigation.dispose);
      var available = [_first, _second];
      final opened = <String>[];
      Widget page() => UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          home: Scaffold(
            body: ManagementBotsPane(
              store: store,
              navigation: navigation,
              worktrees: available,
              isCurrentWorktree: (target) =>
                  resolveManagementBotWorktree(available, target) != null,
              onOpenWorktree: (target) async {
                final choice = resolveManagementBotWorktree(available, target);
                if (choice == null) return false;
                opened.add(choice.workspace.id);
                return true;
              },
            ),
          ),
        ),
      );

      final choose = find.byKey(
        const ValueKey('management-bot-choose-worktree-$oldId'),
      );
      final open = find.byKey(
        const ValueKey('management-bot-open-worktree-$oldId'),
      );
      await tester.pumpWidget(page());
      await tester.pumpAndSettle();
      await tester.ensureVisible(choose);
      await tester.tap(choose);
      await tester.pumpAndSettle();
      expect(find.text('/first'), findsOneWidget);
      expect(find.text('/second'), findsOneWidget);
      await tester.tap(find.text('/second'));
      await tester.pumpAndSettle();
      expect(
        store.bots.single.worktreesBySession[oldId]!.matches(_second.workspace),
        isTrue,
      );
      expect(opened, isEmpty);
      expect(navigation.value, isNull);

      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpAndSettle();
      await tester.pumpWidget(page());
      await tester.pumpAndSettle();
      await tester.ensureVisible(open);
      await tester.tap(open);
      await tester.pumpAndSettle();
      expect(opened, ['tree-b']);
      expect(navigation.value, isNull);

      available = [_first];
      await tester.tap(open);
      await tester.pumpAndSettle();
      expect(opened, ['tree-b']);
      expect(find.text('Worktree is no longer available.'), findsOneWidget);
      await tester.pumpWidget(page());
      await tester.pumpAndSettle();
      expect(tester.widget<TextButton>(open).onPressed, isNull);
      expect(
        find.text('Saved worktree is unavailable. Choose another.'),
        findsOneWidget,
      );

      await tester.ensureVisible(choose);
      await tester.tap(choose);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Clear Worktree'));
      await tester.pumpAndSettle();
      expect(store.bots.single.worktreesBySession, isEmpty);
      expect(open, findsNothing);
      expect(opened, ['tree-b']);
      expect(host.requests, [
        'managementAgent.sessions',
        'managementAgent.sessions',
      ]);
    },
  );

  testWidgets(
    'failed session creation retries same ID and clears pending on Refresh or Archive',
    (tester) async {
      const secondBotId = '00000000-0000-4000-8000-000000000002';
      final host = _Host()
        ..failNextCreate = true
        ..persistOnFailedCreate = true;
      final store = _MemoryStore()
        ..bots = [
          bot,
          const ManagementBot(id: secondBotId, name: 'Second Bot', purpose: ''),
        ];
      final navigation = ManagementBotNavigation();
      addTearDown(navigation.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [runtimeHostClientProvider.overrideWithValue(host)],
          child: MaterialApp(
            home: Scaffold(
              body: ManagementBotsPane(store: store, navigation: navigation),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const Key('management-bot-new-session')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const Key('management-bot-session-provider')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('codex').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Create Session'));
      await tester.pumpAndSettle();

      expect(find.text('Retry Same Session'), findsOneWidget);
      final reservedId = host.created!['managementSessionId'] as String;
      expect(store.bots.first.sessionIds, contains(reservedId));

      // Refresh verifies the Host already created it and clears pending state.
      await tester.tap(find.text('Refresh'));
      await tester.pumpAndSettle();
      expect(find.text('New Session'), findsOneWidget);
      expect(find.text('Retry Same Session'), findsNothing);

      // Simulate another failed create, then archive the bot; other bot stays unblocked.
      host.failNextCreate = true;
      await tester.tap(find.byKey(const Key('management-bot-new-session')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const Key('management-bot-session-provider')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('codex').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Create Session'));
      await tester.pumpAndSettle();
      expect(find.text('Retry Same Session'), findsOneWidget);

      await tester.tap(find.text('Archive Bot'));
      await tester.pumpAndSettle();
      // Selection moves to Second Bot, whose New Session button must be enabled.
      final newSessionBtn = tester.widget<TextButton>(
        find.byKey(const Key('management-bot-new-session')),
      );
      expect(newSessionBtn.onPressed, isNotNull);

      // Show Archived -> Restore Bot works and preserves sessions.
      await tester.tap(find.text('Show Archived'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('management-bot-$botId')));
      await tester.pumpAndSettle();
      expect(find.text('Restore Bot'), findsOneWidget);
      await tester.tap(find.text('Restore Bot'));
      await tester.pumpAndSettle();
      expect(store.bots.first.archived, isFalse);
    },
  );

  testWidgets(
    'selecting empty or archived Bot in sidebar clears stale error and loads archived sessions',
    (tester) async {
      const emptyBotId = '00000000-0000-4000-8000-000000000003';
      const archivedBotId = '00000000-0000-4000-8000-000000000004';
      final host = _Host();
      host.records.removeWhere((r) => r['id'] == oldId);
      final store = _MemoryStore()
        ..bots = [
          bot,
          const ManagementBot(id: emptyBotId, name: 'Empty Bot', purpose: ''),
          const ManagementBot(
            id: archivedBotId,
            name: 'Archived Bot',
            purpose: '',
            sessionIds: [otherId],
            archived: true,
          ),
        ];
      final navigation = ManagementBotNavigation();
      addTearDown(navigation.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [runtimeHostClientProvider.overrideWithValue(host)],
          child: MaterialApp(
            home: Scaffold(
              body: ManagementBotsPane(
                store: store,
                navigation: navigation,
                sidebarListMaxHeight: 240,
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // Trigger Home session unavailable error on first bot.
      await tester.tap(find.byKey(const ValueKey('management-bot-$botId')));
      await tester.pumpAndSettle();
      expect(find.text('Home session is not available.'), findsOneWidget);

      // Selecting Empty Bot clears the stale error.
      final emptyBotRow = find.byKey(
        const ValueKey('management-bot-$emptyBotId'),
      );
      await tester.scrollUntilVisible(
        emptyBotRow,
        100,
        scrollable: find
            .descendant(
              of: find.byKey(const Key('sidebar-bots-scroll')),
              matching: find.byType(Scrollable),
            )
            .first,
      );
      await tester.tap(emptyBotRow);
      await tester.pumpAndSettle();
      expect(find.text('Home session is not available.'), findsNothing);

      // Show archived and tap Archived Bot: verifies its session without opening.
      await tester.tap(find.byKey(const Key('sidebar-bots-more')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Show Archived'));
      await tester.pumpAndSettle();
      final archivedBotRow = find.byKey(
        const ValueKey('management-bot-$archivedBotId'),
      );
      await tester.scrollUntilVisible(
        archivedBotRow,
        100,
        scrollable: find
            .descendant(
              of: find.byKey(const Key('sidebar-bots-scroll')),
              matching: find.byType(Scrollable),
            )
            .first,
      );
      await tester.tap(archivedBotRow);
      await tester.pumpAndSettle();
      expect(find.text('Unlinked'), findsOneWidget);
      expect(navigation.value, isNull);
    },
  );
}
