import 'dart:async';
import 'dart:convert';

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_navigation.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_row.dart';
import 'package:alera/src/features/management_agent/application/management_bot_worktree.dart';
import 'package:alera/src/features/management_agent/presentation/management_chat_platform.dart';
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

final class _MemoryStore {
  List<ManagementBot> bots = [bot];
  List<Map<String, Object?>> schedules = [];
  int revision = 1;
  Map<String, Object?> get document => {
    'revision': revision,
    'bots': [for (final bot in bots) jsonDecode(jsonEncode(bot.toJson()))],
    'schedules': schedules,
  };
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
  final events = StreamController<RuntimeHostEvent>.broadcast();

  /// Null as on a Host that does not record workers.
  Map<String, Object?>? work;
  _MemoryStore store = _MemoryStore();
  bool olderThanApp = false;

  /// No Host has answered yet, as while the app starts.
  bool unreachable = false;
  void Function()? beforeSave;
  String? defaultProvider;

  Iterable<Map<String, Object?>> calls(String method) => requests
      .where((call) => call.$1 == 'managementAgent.$method')
      .map((call) => call.$2);

  Map<String, Object?> _row(Map<String, Object?> record) => {
    'record': Map.of(record),
    'live': live[record['id']] ?? {'phase': 'stopped'},
  };

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => events.stream;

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
      case 'managementAgent.bots':
        if (unreachable) throw StateError('Not connected.');
        if (olderThanApp) {
          throw StateError('Unknown management agent request.');
        }
        return store.document;
      case 'managementAgent.botWork' when work != null:
        return work;
      case 'managementAgent.botWork':
        throw StateError('Unknown management agent request.');
      case 'managementAgent.setBotWorkPaused':
        return work = {
          ...work!,
          'dispatch': {
            'pausedReason': payload['paused'] == true ? 'user' : null,
          },
        };
      case 'managementAgent.saveBots':
        beforeSave?.call();
        beforeSave = null;
        if (payload['expectedRevision'] != store.revision) {
          throw StateError('Bots changed elsewhere. Refresh before retrying.');
        }
        store
          ..revision += 1
          ..bots = [
            for (final row in payload['bots']! as List)
              ManagementBot.fromJson(row),
          ];
        return store.document;
      case 'managementAgent.saveBotSchedule':
        store.schedules
          ..removeWhere((row) => row['id'] == payload['id'])
          ..add({...payload, 'nextRunAt': '2027-01-01T01:00:00Z'});
        return store.document;
      case 'managementAgent.deleteBotSchedule':
        store.schedules.removeWhere((row) => row['id'] == payload['id']);
        return store.document;
      case 'managementAgent.switchAgent':
        final record = records.firstWhere(
          (row) => row['id'] == payload['managementSessionId'],
        );
        record
          ..['provider'] = payload['provider']
          ..['revision'] = (record['revision']! as int) + 1;
        return _row(record);
      case 'managementAgent.createBotSession':
        if (failNextCreate) {
          failNextCreate = false;
          throw StateError('Simulated create timeout');
        }
        records.add({
          'id': payload['managementSessionId'],
          'provider': payload['provider'],
          'title':
              payload['title'] ??
              store.bots.firstWhere((bot) => bot.id == payload['botId']).name,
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

class _LeavingController extends _SidebarController {
  _LeavingController(this.leave);

  final VoidCallback leave;

  @override
  Future<void> selectWorkspaceTab({
    required String workspaceId,
    required String tabId,
  }) async {
    leave();
    await WidgetsBinding.instance.endOfFrame;
    state = state.copyWith(activeTabIdByWorkspace: {workspaceId: tabId});
  }
}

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
  host.store = store;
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
  testWidgets('a worker opens although showing its tab takes the chat away', (
    tester,
  ) async {
    final visible = ValueNotifier(true);
    addTearDown(visible.dispose);
    late WidgetRef chat;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          workbenchControllerProvider.overrideWith(
            () => _LeavingController(() => visible.value = false),
          ),
        ],
        child: MaterialApp(
          home: ValueListenableBuilder(
            valueListenable: visible,
            builder: (_, shown, _) => shown
                ? Consumer(
                    builder: (_, ref, _) {
                      chat = ref;
                      return const SizedBox();
                    },
                  )
                : const SizedBox.shrink(),
          ),
        ),
      ),
    );

    final opened = openManagementWorker(
      chat,
      ManagementAssignment(
        id: 'work',
        title: 'Work',
        state: ManagementAssignmentState.running,
        chatId: oldId,
        projectId: _first.project.id,
        workspaceId: _first.workspace.id,
        workspaceInstanceId: _first.workspace.instanceId!,
        tabId: 'tab',
      ),
    );
    await tester.pump();

    expect(await opened, isTrue);
    expect(visible.value, isFalse);
  });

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
              child: ProjectWorkbenchSidebar(botNavigation: navigation),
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

    final room = find.byKey(const Key('sidebar-rail-group-chat'));
    expect(
      tester.getTopRight(room).dx,
      lessThanOrEqualTo(tester.getTopLeft(bots).dx),
    );
    await tester.tap(room);
    await tester.pumpAndSettle();
    expect(navigation.value?.sessionId, ManagementBotTab.roomId);
    expect(navigation.value?.host, same(host));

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

  testWidgets('a Bot row counts its workers and can pause them', (
    tester,
  ) async {
    final host = _Host();
    final navigation = ManagementBotNavigation();
    await _pumpSection(tester, host, _MemoryStore(), navigation);
    expect(find.byTooltip('Active Workers'), findsNothing);

    host.work = {
      'botId': botId,
      'dispatch': {'pausedReason': null},
      'assignments': [
        {'id': 'a', 'state': 'running'},
        {'id': 'b', 'state': 'reported'},
      ],
    };
    host.events.add(const RuntimeHostEvent(aleraRuntimeHostConnectedEvent, {}));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Active Workers'), findsOneWidget);
    expect(find.text('1'), findsOneWidget);

    await _menu(tester, _botRow, 'Pause Workers');
    expect(find.byTooltip('Workers Paused'), findsOneWidget);
    await _menu(tester, _botRow, 'Resume Workers');
    expect(find.byTooltip('Active Workers'), findsOneWidget);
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
    expect(host.calls('createBotSession').single, {
      'botId': created.id,
      'managementSessionId': chat,
      'provider': 'claude',
    });
    expect(host.calls('startSession'), isEmpty);
    // Its first chat is called like the Bot.
    final row = find.byKey(ValueKey('management-bot-session-$chat'));
    expect(
      find.descendant(of: row, matching: find.text('Scout')),
      findsOneWidget,
    );
    // Conversations of others are never offered or shown.
    expect(find.text('Someone Else'), findsNothing);
  });

  testWidgets('the list marks the chat on screen, wherever it was opened', (
    tester,
  ) async {
    final host = _Host();
    await _pumpSection(tester, host, _MemoryStore(), ManagementBotNavigation());
    await _menu(tester, _botRow, 'New Chat');
    final chat = host.calls('createBotSession').single['managementSessionId'];
    bool selected(Object? id) => tester
        .widget<ManagementBotRow<Object?>>(
          find.byKey(ValueKey('management-bot-session-$id')),
        )
        .selected;
    expect(selected(chat), isTrue);
    final tabs = ProviderScope.containerOf(tester.element(_botRow))
        .read(managementBotTabsProvider.notifier);
    tabs.open(oldId);
    await tester.pumpAndSettle();
    expect((selected(oldId), selected(chat)), (true, false));
    tabs.showWorkspace();
    await tester.pumpAndSettle();
    expect(selected(oldId), isFalse);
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
      host.calls('createBotSession').map((call) => call['managementSessionId']),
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
    expect(host.calls('saveBots'), isEmpty);
    await tester.tap(find.text('Keep Private'));
    await tester.pumpAndSettle();
    expect(navigation.value?.sessionId, otherId);
    expect(store.bots.single.sharesPurpose, isFalse);

    // The default Agent wins over the alphabetical first one.
    await _menu(tester, _botRow, 'New Chat');
    expect(host.calls('createBotSession').single['provider'], 'codex');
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

  testWidgets('an older Host is explained instead of losing Bots', (
    tester,
  ) async {
    final host = _Host()..olderThanApp = true;
    await _pumpSection(tester, host, _MemoryStore(), ManagementBotNavigation());
    expect(find.textContaining('older than this app'), findsOneWidget);
    expect(host.calls('saveBots'), isEmpty);
  });

  testWidgets('Bots appear by themselves once the Host is connected', (
    tester,
  ) async {
    final host = _Host()..unreachable = true;
    await _pumpSection(tester, host, _MemoryStore(), ManagementBotNavigation());
    expect(find.textContaining('Could not load Bots'), findsOneWidget);
    expect(_botRow, findsNothing);

    host.unreachable = false;
    host.events.add(const RuntimeHostEvent(aleraRuntimeHostConnectedEvent, {}));
    await tester.pumpAndSettle();
    expect(_botRow, findsOneWidget);
    expect(find.textContaining('Could not load Bots'), findsNothing);
  });

  testWidgets('Bots appear by themselves after a failed first load', (
    tester,
  ) async {
    final host = _Host()..unreachable = true;
    await _pumpSection(tester, host, _MemoryStore(), ManagementBotNavigation());
    final failed = find.textContaining('Could not load Bots');
    expect(failed, findsOneWidget);

    // Trying again neither hides the message nor adds a second one.
    await tester.pump(const Duration(seconds: 4));
    expect(failed, findsOneWidget);
    expect(host.calls('bots').length, greaterThan(1));

    host.unreachable = false;
    await tester.pump(const Duration(seconds: 4));
    await tester.pumpAndSettle();
    expect(_botRow, findsOneWidget);
    expect(failed, findsNothing);
    expect(host.calls('saveBots'), isEmpty);
  });

  testWidgets('a change made elsewhere is kept when both save', (tester) async {
    final host = _Host();
    final store = _MemoryStore();
    await _pumpSection(tester, host, store, ManagementBotNavigation());
    host.beforeSave = () => store
      ..revision += 1
      ..bots = [store.bots.single.copyWith(name: 'Renamed on the phone')];
    await _menu(tester, _botRow, 'Archive Bot');
    expect(store.bots.single.name, 'Renamed on the phone');
    expect(store.bots.single.archived, isTrue);
    expect(host.calls('saveBots'), hasLength(2));
  });

  testWidgets('a schedule can be added and deleted from the Bot menu', (
    tester,
  ) async {
    final host = _Host();
    final store = _MemoryStore();
    await _pumpSection(tester, host, store, ManagementBotNavigation());
    await _menu(tester, _botRow, 'Schedules');
    if (find.text('Keep Private').evaluate().isNotEmpty) {
      await tester.tap(find.text('Keep Private'));
      await tester.pumpAndSettle();
    }
    await tester.tap(find.byKey(const Key('management-bot-schedule-new')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('management-bot-schedule-name')),
      'Morning check',
    );
    await tester.enterText(
      find.byKey(const Key('management-bot-schedule-task')),
      'Summarize open work.',
    );
    await tester.pump();
    final save = find.byKey(const Key('management-bot-schedule-save'));
    await tester.ensureVisible(save);
    await tester.tap(save);
    await tester.pumpAndSettle();
    final sent = host.calls('saveBotSchedule').single;
    expect(sent['botId'], bot.id);
    expect(sent['schedule'], {
      'recurring': {'cron': '0 9 * * *', 'timezone': ''},
    });
    expect(find.text('Morning check'), findsOneWidget);
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    expect(host.calls('deleteBotSchedule'), isEmpty);
    await tester.tap(find.text('Delete Schedule'));
    await tester.pumpAndSettle();
    expect(store.schedules, isEmpty);
  });

  testWidgets('a chat continues with another Agent', (tester) async {
    final host = _Host();
    final store = _MemoryStore();
    final navigation = ManagementBotNavigation();
    await _pumpSection(tester, host, store, navigation);
    await tester.tap(_botRow);
    await tester.pumpAndSettle();
    final current = host.records.firstWhere((row) => row['id'] == oldId);
    final next = current['provider'] == 'codex' ? 'claude' : 'codex';
    await _menu(
      tester,
      find.byKey(const ValueKey('management-bot-session-$oldId')),
      'Change Agent',
    );
    await tester.tap(find.byKey(ValueKey('management-agent-choice-$next')));
    await tester.pumpAndSettle();
    final call = host.calls('switchAgent').single;
    expect(call['managementSessionId'], oldId);
    expect(call['provider'], next);
    expect(navigation.value?.sessionId, oldId, reason: 'The chat is kept.');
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
      final target = managementBotWorktreeOf(b.workspace);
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
      final target = managementBotWorktreeOf(_second.workspace);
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

  test('timings round trip and unknown ones keep their cron text', () {
    for (final (cron, frequency) in [
      ('5 * * * *', ManagementBotFrequency.hourly),
      ('30 8 * * *', ManagementBotFrequency.daily),
      ('30 8 * * 1-5', ManagementBotFrequency.weekdays),
      ('30 8 * * 0', ManagementBotFrequency.weekly),
      ('30 8 * * 3', ManagementBotFrequency.weekly),
      ('*/10 8 1 * *', ManagementBotFrequency.custom),
      ('0 * * * 1-5', ManagementBotFrequency.custom),
    ]) {
      final json = {
        'recurring': {'cron': cron, 'timezone': 'Asia/Taipei'},
      };
      final timing = ManagementBotTiming.fromJson(json);
      expect(timing.frequency, frequency, reason: cron);
      expect(timing.toJson(), json);
    }
    final once = ManagementBotTiming.fromJson({
      'oneTime': {'at': '2027-01-02T03:04:00.000Z', 'timezone': ''},
    });
    expect(once.toJson(), {
      'oneTime': {'at': '2027-01-02T03:04:00.000Z', 'timezone': ''},
    });
  });
}
