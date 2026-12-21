import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/management_agent/application/management_bot_navigation.dart';
import 'package:alera/src/features/management_agent/application/management_bot_worktree.dart';
import 'package:alera/src/features/management_agent/application/management_bots_store.dart';
import 'package:alera/src/features/management_agent/presentation/management_bots_pane.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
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

void main() {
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

    await tester.tap(find.text('Link existing session'));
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
    await tester.tap(find.text('Create session'));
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
}
