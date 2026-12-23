import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/management_agent/application/management_bot_listing.dart';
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
import 'package:flutter/gestures.dart';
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
  ownSessionIds: [oldId],
  sharesPurpose: true,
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
  final requests = <(String, Map<String, Object?>)>[];
  final records = <Map<String, Object?>>[
    {
      'id': oldId,
      'title': 'Existing',
      'provider': 'codex',
      'revision': 1,
      'updatedAt': '2026-01-01',
    },
    {'id': otherId, 'title': 'Someone Else', 'provider': 'claude'},
  ];
  final live = <String, Map<String, Object?>>{};
  List<String> providers = ['codex', 'claude'];
  bool failNextCreate = false;
  bool knowsInstructions = true;
  String? defaultProvider;

  Iterable<Map<String, Object?>> calls(String method) => requests
      .where((call) => call.$1 == 'managementAgent.$method')
      .map((call) => call.$2);

  Map<String, Object?> _row(Map<String, Object?> record) => {
    'record': Map.of(record),
    'live': live[record['id']] ?? {'phase': 'stopped'},
  };

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    requests.add((type, Map.of(payload)));
    switch (type) {
      case 'managementAgent.sessions':
        return {'items': records.map(_row).toList()};
      case 'managementAgent.providers':
        return {
          'items': [
            for (final id in providers) {'provider': id, 'available': true},
          ],
        };
      case 'managementAgent.preferences':
        return {
          'preferences': {
            'mcpEnabled': true,
            'defaultProvider': defaultProvider,
          },
        };
      case 'managementAgent.setSessionInstructions':
        if (!knowsInstructions) throw StateError('Unknown request');
        return {'saved': true};
      case 'managementAgent.createSession':
        if (failNextCreate) {
          failNextCreate = false;
          throw StateError('Simulated create timeout');
        }
        records.add({
          'id': payload['managementSessionId'],
          'provider': payload['provider'],
          'title': payload['title'],
          'revision': 0,
        });
        return _row(records.last);
      case 'managementAgent.updateSession':
        final record = records.firstWhere(
          (row) => row['id'] == payload['managementSessionId'],
        );
        if (payload['expectedRevision'] != record['revision']) {
          throw StateError('Conflict');
        }
        record
          ..['title'] = payload['title']
          ..['archived'] = payload['archived']
          ..['revision'] = (record['revision']! as int) + 1;
        return _row(record);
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

Future<void> _pumpSection(
  WidgetTester tester,
  _Host host,
  _MemoryStore store,
  ManagementBotNavigation navigation, {
  List<ManagementBotWorktreeChoice> Function()? worktrees,
  List<String>? opened,
}) async {
  tester.view.physicalSize = const Size(900, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  addTearDown(navigation.dispose);
  final available = worktrees ?? () => const [];
  await tester.pumpWidget(
    ProviderScope(
      overrides: [runtimeHostClientProvider.overrideWithValue(host)],
      child: MaterialApp(
        home: Scaffold(
          body: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 300,
              child: ManagementBotsPane(
                store: store,
                navigation: navigation,
                maxListHeight: 500,
                worktrees: available(),
                isCurrentWorktree: (target) =>
                    resolveManagementBotWorktree(available(), target) != null,
                onOpenWorktree: (target) async {
                  final choice = resolveManagementBotWorktree(
                    available(),
                    target,
                  );
                  if (choice == null) return false;
                  opened?.add(choice.workspace.id);
                  return true;
                },
              ),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _menu(WidgetTester tester, Finder row, String action) async {
  await tester.tap(row, buttons: kSecondaryButton);
  await tester.pumpAndSettle();
  await tester.tap(find.text(action).last);
  await tester.pumpAndSettle();
}

final _botRow = find.byKey(const ValueKey('management-bot-$botId'));

void main() {
  testWidgets('stacked sidebar keeps Projects visible while using Bots', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 475);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final host = _Host();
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
                botsStore: _MemoryStore(),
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
    expect(
      tester.getTopLeft(bots).dy,
      lessThan(tester.getTopLeft(projects).dy),
    );
    expect(_botRow, findsOneWidget);
    expect(navigation.value, isNull);

    await tester.tap(find.byKey(const Key('sidebar-bots-collapse')));
    await tester.pumpAndSettle();
    expect(_botRow, findsNothing);
    expect(tree, findsOneWidget);
    await tester.tap(find.byKey(const Key('sidebar-bots-collapse')));
    await tester.pumpAndSettle();

    await tester.tap(_botRow);
    await tester.pumpAndSettle();
    expect(navigation.value?.sessionId, oldId);
    expect(navigation.value?.host, same(host));
    expect(tree, findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a new Bot gets its own chat without starting anything', (
    tester,
  ) async {
    final host = _Host();
    final store = _MemoryStore()..bots = [];
    final navigation = ManagementBotNavigation();
    await _pumpSection(tester, host, store, navigation);
    expect(find.byKey(const Key('sidebar-bots-empty')), findsOneWidget);

    await tester.tap(find.byKey(const Key('sidebar-bots-empty-new')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('management-bot-name')),
      'Scout',
    );
    await tester.enterText(
      find.byKey(const Key('management-bot-purpose')),
      'Watch CI',
    );
    await tester.pump();
    expect(store.bots, isEmpty);
    await tester.tap(find.byKey(const Key('management-bot-save')));
    await tester.pumpAndSettle();

    final created = store.bots.single;
    final chat = created.sessionIds.single;
    expect([oldId, otherId], isNot(contains(chat)));
    expect(navigation.value?.sessionId, chat);
    expect(host.calls('createSession').single, {
      'managementSessionId': chat,
      'provider': 'claude',
      'title': 'Scout',
      'mcpEnabled': true,
    });
    expect(host.calls('setSessionInstructions').single, {
      'managementSessionId': chat,
      'botId': created.id,
      'name': 'Scout',
      'purpose': 'Watch CI',
    });
    expect(host.calls('startSession'), isEmpty);
    expect(find.text('Home Chat'), findsOneWidget);
    // Conversations of others are never offered or shown.
    expect(find.text('Someone Else'), findsNothing);
  });

  testWidgets('an interrupted creation continues with the same chat', (
    tester,
  ) async {
    final host = _Host()..failNextCreate = true;
    final store = _MemoryStore()..bots = [];
    final navigation = ManagementBotNavigation();
    await _pumpSection(tester, host, store, navigation);
    await tester.tap(find.byKey(const Key('management-bot-add')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Browse Templates').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Release Helper'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('management-bot-save')));
    await tester.pumpAndSettle();
    expect(navigation.value, isNull);
    expect(find.textContaining('its chat is not ready yet'), findsOneWidget);
    final saved = store.bots.single;
    expect(saved.name, 'Release Helper');

    await tester.tap(find.byKey(ValueKey('management-bot-${saved.id}')));
    await tester.pumpAndSettle();
    expect(navigation.value?.sessionId, saved.sessionIds.single);
    expect(store.bots.single.sessionIds, saved.sessionIds);
    expect(
      host.calls('createSession').map((call) => call['managementSessionId']),
      [saved.sessionIds.single, saved.sessionIds.single],
    );
    expect(find.textContaining('its chat is not ready yet'), findsNothing);
  });

  testWidgets('chats are added, removed and archived with their Bot', (
    tester,
  ) async {
    final host = _Host();
    final store = _MemoryStore();
    final navigation = ManagementBotNavigation();
    await _pumpSection(tester, host, store, navigation);
    await _menu(tester, _botRow, 'New Chat');
    expect(store.bots.single.sessionIds, hasLength(2));
    final chat = store.bots.single.sessionIds.last;
    expect(navigation.value?.sessionId, chat);

    await _menu(
      tester,
      find.byKey(ValueKey('management-bot-session-$chat')),
      'Remove Chat',
    );
    await tester.tap(find.widgetWithText(FilledButton, 'Remove Chat'));
    await tester.pumpAndSettle();
    expect(store.bots.single.sessionIds, [oldId]);
    expect(
      host.records.firstWhere((row) => row['id'] == chat)['archived'],
      isTrue,
    );

    await _menu(tester, _botRow, 'Delete Bot');
    await tester.tap(find.widgetWithText(FilledButton, 'Delete Bot'));
    await tester.pumpAndSettle();
    expect(store.bots, isEmpty);
    expect(host.records.first['archived'], isTrue);
    expect(host.records[1]['archived'], isNull);
    expect(host.calls('stop'), isEmpty);
  });

  testWidgets('a Bot of an earlier version asks before sharing its note', (
    tester,
  ) async {
    final host = _Host()..defaultProvider = 'codex';
    final store = _MemoryStore()
      ..bots = [
        ManagementBot.fromJson({
          ...bot.toJson()..remove('sharesPurpose'),
          'purpose': 'My private note',
          'sessionIds': [otherId],
        }),
      ];
    final navigation = ManagementBotNavigation();
    await _pumpSection(tester, host, store, navigation);
    await tester.tap(_botRow);
    await tester.pumpAndSettle();
    expect(find.text('My private note'), findsOneWidget);
    expect(host.calls('setSessionInstructions'), isEmpty);
    await tester.tap(find.text('Keep Private'));
    await tester.pumpAndSettle();
    expect(navigation.value?.sessionId, otherId);
    expect(host.calls('setSessionInstructions').single['purpose'], '');
    expect(store.bots.single.sharesPurpose, isFalse);

    // The default Agent wins over the alphabetical first one.
    await _menu(tester, _botRow, 'New Chat');
    expect(host.calls('createSession').single['provider'], 'codex');
    final chat = store.bots.single.ownSessionIds.single;

    await _menu(tester, _botRow, 'Delete Bot');
    await tester.tap(find.widgetWithText(FilledButton, 'Delete Bot'));
    await tester.pumpAndSettle();
    expect(store.bots, isEmpty);
    bool archived(String id) =>
        host.records.firstWhere((row) => row['id'] == id)['archived'] == true;
    expect(archived(chat), isTrue);
    expect(archived(otherId), isFalse, reason: 'It was only linked.');
  });

  testWidgets('a waiting Bot is visible, and archive can be undone', (
    tester,
  ) async {
    final host = _Host()
      ..live[oldId] = {'phase': 'running', 'pendingApprovals': 1};
    final store = _MemoryStore();
    final navigation = ManagementBotNavigation();
    await _pumpSection(tester, host, store, navigation);
    expect(find.text('Needs You'), findsOneWidget);
    expect(find.byKey(const Key('sidebar-bots-waiting')), findsOneWidget);
    host.live[oldId] = {'phase': 'running'};
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    expect(find.text('Working'), findsOneWidget);

    await _menu(tester, _botRow, 'Archive Bot');
    expect(_botRow, findsNothing);
    await tester.tap(find.byKey(const Key('sidebar-bots-more')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show Archived'));
    await tester.pumpAndSettle();
    await _menu(tester, _botRow, 'Restore Bot');
    expect(store.bots.single.archived, isFalse);
    expect(store.bots.single.sessionIds, [oldId]);
  });

  testWidgets('an older Host still opens the chat and explains the limit', (
    tester,
  ) async {
    final host = _Host()..knowsInstructions = false;
    final navigation = ManagementBotNavigation();
    await _pumpSection(tester, host, _MemoryStore(), navigation);
    await tester.tap(_botRow);
    await tester.pumpAndSettle();
    expect(navigation.value?.sessionId, oldId);
    expect(find.textContaining('could not be shared'), findsOneWidget);
  });

  testWidgets('a worktree bookmark opens the exact worktree or stops', (
    tester,
  ) async {
    final host = _Host();
    final store = _MemoryStore();
    final navigation = ManagementBotNavigation();
    final opened = <String>[];
    var available = [_first, _second];
    await _pumpSection(
      tester,
      host,
      store,
      navigation,
      worktrees: () => available,
      opened: opened,
    );
    await tester.tap(_botRow);
    await tester.pumpAndSettle();
    final chat = find.byKey(const ValueKey('management-bot-session-$oldId'));
    await _menu(tester, chat, 'Choose Worktree');
    await tester.tap(find.text('/second'));
    await tester.pumpAndSettle();
    expect(
      store.bots.single.worktreesBySession[oldId]!.matches(_second.workspace),
      isTrue,
    );
    await _menu(tester, chat, 'Go to Worktree');
    expect(opened, ['tree-b']);
    available = [_first];
    await _menu(tester, chat, 'Go to Worktree');
    expect(opened, ['tree-b']);
    expect(find.text('Worktree is no longer available.'), findsOneWidget);
  });

  test('order, search and optional fields', () {
    ManagementBot named(int id, String name, {bool pinned = false}) =>
        ManagementBot(
          id: '00000000-0000-4000-8000-00000000010$id',
          name: name,
          purpose: '',
          pinned: pinned,
          sessionIds: ['00000000-0000-4000-8000-00000000020$id'],
        );
    final bots = [
      named(1, 'Zed'),
      named(2, 'Amy'),
      named(3, 'Max', pinned: true),
    ];
    ManagementBotChat chat(int id, {int pending = 0, String at = ''}) =>
        ManagementBotChat(
          id: '00000000-0000-4000-8000-00000000020$id',
          title: id == 2 ? 'Fix login' : '',
          pendingApprovals: pending,
          updatedAt: at,
        );
    List<String> names(ManagementBotSort sort, {String query = ''}) =>
        listManagementBots(
          bots,
          {
            for (final row in [
              chat(1, at: '2026-02'),
              chat(2, pending: 1, at: '2026-01'),
              chat(3),
            ])
              row.id: row,
          },
          sort: sort,
          query: query,
        ).map((bot) => bot.name).toList();
    expect(names(ManagementBotSort.manual), ['Max', 'Zed', 'Amy']);
    expect(names(ManagementBotSort.name), ['Max', 'Amy', 'Zed']);
    expect(names(ManagementBotSort.smart), ['Max', 'Amy', 'Zed']);
    expect(names(ManagementBotSort.manual, query: 'LOGIN'), ['Amy']);

    final full = bot.copyWith(avatar: 'pet', provider: 'codex', pinned: true);
    expect(ManagementBot.fromJson(full.toJson()).toJson(), full.toJson());
    expect(bot.toJson().keys, isNot(contains('pinned')));
  });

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
}
