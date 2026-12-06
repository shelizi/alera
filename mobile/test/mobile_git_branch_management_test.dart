import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_branch_manager_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_compare_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

final _head = 'a' * 40;
final _older = 'b' * 40;
final _unmerged = 'c' * 40;

Map<String, Object?> _row(
  String name,
  String oid, {
  bool held = false,
  bool merged = true,
}) => {'name': name, 'oid': oid, 'protected': held, 'merged': merged};

Map<String, Object?> _wire({
  List<Map<String, Object?>>? items,
  String instance = 'instance',
  bool truncated = false,
  bool busy = false,
}) => {
  'workspaceId': 'ws',
  'projectId': 'p',
  'instanceId': instance,
  'branch': 'main',
  'headOid': _head,
  'operationInProgress': busy,
  'truncated': truncated,
  'items':
      items ??
      [
        _row('main', _head, held: true),
        _row('feature/old', _older),
        _row('feature/held', _older, held: true),
        _row('feature/unmerged', _unmerged, merged: false),
      ],
};

Map<String, Object?> _result(
  Map<String, Object?> wire,
  Map<String, Object?> payload,
) {
  final action = payload['action'] as String;
  final source = payload['sourceBranch'] as String;
  final oid = payload['sourceOid'] as String;
  final destination = payload['newBranch'] as String?;
  final items = List<Map<String, Object?>>.from(wire['items'] as List);
  final old = items.singleWhere((item) => item['name'] == source);
  if (action != 'create') items.removeWhere((item) => item['name'] == source);
  if (destination != null) {
    items.add(_row(destination, oid, merged: old['merged'] == true));
  }
  return {
    ...wire,
    'items': items,
    'action': action,
    'sourceBranch': source,
    'sourceOid': oid,
    'newBranch': destination,
  };
}

class _Client extends FakeTerminalClient
    implements MobileWorkspaceGitBranchManageClient {
  Map<String, Object?> wire = _wire();
  bool supported = true;
  bool fail = false;
  final mutations = <Map<String, Object?>>[];
  int loads = 0;

  @override
  bool get supportsWorkspaceGitBranchManage => supported;

  @override
  Future<MobileLocalBranchCatalog> loadWorkspaceGitBranches(
    String workspaceId,
  ) async {
    loads++;
    expect(workspaceId, 'ws');
    return MobileLocalBranchCatalog.fromJson(wire);
  }

  @override
  Future<MobileLocalBranchCatalog> mutateWorkspaceGitBranch(
    MobileLocalBranchCatalog observed,
    MobileLocalBranchAction action,
    MobileLocalBranch source, {
    String? newBranch,
  }) async {
    final payload = observed.requestFor(action, source, newBranch: newBranch);
    mutations.add(payload);
    if (fail) throw StateError('Lost reply');
    wire = _result(wire, payload);
    return observed.verifyReceipt(wire, action, source, newBranch: newBranch);
  }
}

class _BrowserClient extends _Client implements MobileRuntimeClient {
  bool historyPaging = true;
  final historyRequests = <MobileGitSelectedBranch?>[];
  final compareRequests = <(String?, String)>[];

  @override
  bool get supportsWorkspaceGitHistory => true;
  @override
  bool get supportsWorkspaceGitBranchHistory => true;
  @override
  bool get supportsWorkspaceGitHistoryPaging => historyPaging;
  @override
  bool get supportsWorkspaceGitCompare => true;

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistoryPage(
    String workspaceId, {
    required MobileGitBranchScope scope,
    MobileGitSelectedBranch? selectedBranch,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    expect(workspaceId, 'ws');
    expect(scope, MobileGitBranchScope.all);
    historyRequests.add(selectedBranch);
    return MobileWorkspaceGitHistory(
      branch: 'main',
      branchScope: scope.wireName,
      selectedBranch: selectedBranch,
      paged: true,
      truncated: false,
      commits: const [],
    );
  }

  @override
  Future<MobileWorkspaceGitComparison> compareWorkspaceGitBranchCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  }) async {
    expect(workspaceId, 'ws');
    compareRequests.add((baseCommit, targetCommit));
    return MobileWorkspaceGitComparison(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      includeBranches: true,
      truncated: false,
      items: const [],
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _BrowserConnection extends HostConnectionController {
  _BrowserConnection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

Future<void> _mount(WidgetTester tester, _Client client) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetViewInsets);
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        workspaceClientProvider('host').overrideWith((_) async => client),
        if (client is _BrowserClient)
          hostConnectionControllerProvider.overrideWith2(
            (_) => _BrowserConnection(client),
          ),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: const WorkspaceGitBranchManagerScreen(
          hostId: 'host',
          workspaceId: 'ws',
          workspaceName: 'Example worktree',
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
  expect(finder.hitTestable(), findsOneWidget);
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Finder get _branchName => find.widgetWithText(TextField, 'New branch name');
Finder get _query =>
    find.widgetWithText(TextField, 'Find local branch or commit');

Future<void> _filter(WidgetTester tester, String value) async {
  await tester.enterText(_query, value);
  await tester.pumpAndSettle();
}

void main() {
  test('exact local names, protected and merged eligibility, and malformed catalog', () {
    final catalog = MobileLocalBranchCatalog.fromJson(_wire());
    for (final name in [
      '',
      'HEAD',
      'refs/heads/test',
      '-f',
      'a..b',
      'a@{b',
      'a b',
      '/a',
      'a/',
      'a/.b',
      'a.lock',
      'a.',
      'a\\b',
      'a?b',
    ]) {
      expect(validMobileLocalBranchName(name), isFalse, reason: name);
    }
    expect(validMobileLocalBranchName('feat/中文'), isTrue);
    expect(
      catalog.permits(
        MobileLocalBranchAction.create,
        catalog.find('main')!,
        newBranch: 'feature/new',
      ),
      isTrue,
    );
    expect(
      catalog.permits(
        MobileLocalBranchAction.rename,
        catalog.find('feature/held')!,
        newBranch: 'feature/new',
      ),
      isFalse,
    );
    expect(
      catalog.permits(MobileLocalBranchAction.delete, catalog.find('main')!),
      isFalse,
    );
    expect(
      catalog.permits(
        MobileLocalBranchAction.delete,
        catalog.find('feature/unmerged')!,
      ),
      isFalse,
    );
    expect(
      catalog.permits(
        MobileLocalBranchAction.delete,
        catalog.find('feature/old')!,
      ),
      isTrue,
    );
    expect(
      MobileLocalBranchCatalog.fromJson(_wire(truncated: true)).canMutate,
      isFalse,
    );
    expect(
      MobileLocalBranchCatalog.fromJson(_wire(busy: true)).canMutate,
      isFalse,
    );
    expect(
      () => MobileLocalBranchCatalog.fromJson(
        _wire(items: [_row('main', _head), _row('main', _head)]),
      ),
      throwsFormatException,
    );
  });

  testWidgets(
    'mobile creates from exact HEAD, renames unused branch, deletes only after confirmation',
    (tester) async {
      final client = _Client();
      await _mount(tester, client);
      await _tap(tester, find.text('New branch from HEAD'));
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();
      await tester.enterText(_branchName, 'feature/old');
      await tester.pumpAndSettle();
      expect(find.text('Branch already exists'), findsOneWidget);
      expect(
        tester
            .widget<FilledButton>(
              find.widgetWithText(FilledButton, 'Create branch'),
            )
            .onPressed,
        isNull,
      );
      await tester.enterText(_branchName, 'feature/new');
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      await _tap(tester, find.widgetWithText(FilledButton, 'Create branch'));
      expect(client.mutations.single['sourceOid'], _head);
      expect(client.mutations.single['expectedInstanceId'], 'instance');
      expect(
        find.text('Created feature/new. Current checkout unchanged.'),
        findsOneWidget,
      );
      await _tap(tester, find.byTooltip('Actions for feature/new'));
      await _tap(tester, find.text('Rename branch'));
      await tester.enterText(_branchName, 'feature/renamed');
      await tester.pumpAndSettle();
      await _tap(tester, find.widgetWithText(FilledButton, 'Rename branch'));
      expect(client.mutations.last['sourceBranch'], 'feature/new');
      expect(client.mutations.last['newBranch'], 'feature/renamed');
      expect(
        find.text('Renamed feature/new to feature/renamed.'),
        findsOneWidget,
      );
      await _tap(tester, find.byTooltip('Actions for feature/renamed'));
      await _tap(tester, find.text('Delete merged branch'));
      expect(find.text('Delete merged branch?'), findsOneWidget);
      expect(client.mutations, hasLength(2));
      await _tap(tester, find.text('Cancel'));
      expect(client.mutations, hasLength(2));
      await _tap(tester, find.byTooltip('Actions for feature/renamed'));
      await _tap(tester, find.text('Delete merged branch'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Delete branch'));
      expect(client.mutations.map((item) => item['action']), [
        'create',
        'rename',
        'delete',
      ]);
      expect(client.mutations.last['sourceOid'], _head);
      expect(find.text('Deleted feature/renamed.'), findsOneWidget);
      expect(client.loads, 4);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'branch filter and menus protect held and unmerged branches; stale review aborts',
    (tester) async {
      final client = _Client();
      await _mount(tester, client);
      await _filter(tester, 'held');
      await _tap(tester, find.byTooltip('Actions for feature/held'));
      expect(
        tester
            .widget<PopupMenuItem<String>>(
              find.widgetWithText(PopupMenuItem<String>, 'Rename branch'),
            )
            .enabled,
        isFalse,
      );
      expect(
        tester
            .widget<PopupMenuItem<String>>(
              find.widgetWithText(
                PopupMenuItem<String>,
                'Delete merged branch',
              ),
            )
            .enabled,
        isFalse,
      );
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      await _filter(tester, 'unmerged');
      await _tap(tester, find.byTooltip('Actions for feature/unmerged'));
      expect(
        tester
            .widget<PopupMenuItem<String>>(
              find.widgetWithText(
                PopupMenuItem<String>,
                'Delete merged branch',
              ),
            )
            .enabled,
        isFalse,
      );
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      await _filter(tester, 'old');
      await _tap(tester, find.byTooltip('Actions for feature/old'));
      await _tap(tester, find.text('Create branch from here'));
      await tester.enterText(_branchName, 'feature/from-old');
      await tester.pumpAndSettle();
      client.wire = _wire(instance: 'replacement');
      await _tap(tester, find.widgetWithText(FilledButton, 'Create branch'));
      expect(client.mutations, isEmpty);
      expect(
        find.text(
          'Branch operation not confirmed. Refresh and review before retrying.',
        ),
        findsOneWidget,
      );
      await _tap(tester, find.byTooltip('Refresh branches'));
      expect(find.text('1 of 4 branches'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('lost mutation reply requires refresh and does not retry', (
    tester,
  ) async {
    final client = _Client()..fail = true;
    await _mount(tester, client);
    await _filter(tester, 'old');
    await _tap(tester, find.byTooltip('Actions for feature/old'));
    await _tap(tester, find.text('Delete merged branch'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Delete branch'));
    expect(client.mutations, hasLength(1));
    expect(find.text('Refresh branch list'), findsOneWidget);
    expect(find.byTooltip('Actions for feature/old'), findsNothing);
    await _tap(tester, find.byTooltip('Refresh branches'));
    expect(client.mutations, hasLength(1));
  });

  testWidgets(
    'branch actions open exact history and HEAD comparison without mutations',
    (tester) async {
      final client = _BrowserClient();
      await _mount(tester, client);
      await _filter(tester, 'old');
      await _tap(tester, find.byTooltip('Actions for feature/old'));
      await _tap(tester, find.text('View branch history'));
      final history = tester.widget<WorkspaceGitHistoryScreen>(
        find.byType(WorkspaceGitHistoryScreen),
      );
      expect(history.workspaceName, 'Example worktree');
      expect(history.initialScope, MobileGitBranchScope.all);
      expect(client.historyRequests.single?.name, 'feature/old');
      expect(client.historyRequests.single?.remote, false);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.text('1 of 4 branches'), findsOneWidget);
      await _tap(tester, find.byTooltip('Actions for feature/old'));
      await _tap(tester, find.text('Compare with current HEAD'));
      final comparison = tester.widget<WorkspaceGitCompareScreen>(
        find.byType(WorkspaceGitCompareScreen),
      );
      expect(comparison.includeBranches, isTrue);
      expect(client.compareRequests.single, (_head, _older));
      expect(client.mutations, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'stale branch compare is blocked and matching HEAD cannot compare',
    (tester) async {
      final client = _BrowserClient()..historyPaging = false;
      await _mount(tester, client);
      await _filter(tester, 'main');
      await _tap(tester, find.byTooltip('Actions for main'));
      expect(find.text('View branch history'), findsNothing);
      expect(
        tester
            .widget<PopupMenuItem<String>>(
              find.widgetWithText(
                PopupMenuItem<String>,
                'Compare with current HEAD',
              ),
            )
            .enabled,
        isFalse,
      );
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      await _filter(tester, 'old');
      await _tap(tester, find.byTooltip('Actions for feature/old'));
      client.wire = _wire(instance: 'changed');
      await _tap(tester, find.text('Compare with current HEAD'));
      expect(find.byType(WorkspaceGitCompareScreen), findsNothing);
      expect(
        find.text(
          'Branch selection changed or could not be verified. Refresh branches.',
        ),
        findsOneWidget,
      );
      expect(client.compareRequests, isEmpty);
      expect(client.mutations, isEmpty);
    },
  );

  testWidgets(
    'copies full commit ID from filtered branch without changing Git',
    (tester) async {
      final client = _Client();
      String? copied;
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.setData') {
            copied = (call.arguments as Map)['text'] as String;
          }
          return null;
        },
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.platform,
          null,
        ),
      );
      await _mount(tester, client);
      await _filter(tester, 'old');
      await _tap(tester, find.byTooltip('Actions for feature/old'));
      expect(find.text('View branch history'), findsNothing);
      expect(find.text('Compare with current HEAD'), findsNothing);
      await _tap(tester, find.text('Copy full commit ID'));
      expect(copied, _older);
      expect(find.text('Commit ID copied'), findsOneWidget);
      expect(client.mutations, isEmpty);
    },
  );

  test('authenticated branch RPC negotiates capability and verifies full mutation receipt', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[];
    final requests = <Map<String, Object?>>[];
    var wire = _wire();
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
        final req = jsonDecode(raw as String) as Map<String, Object?>;
        requests.add(req);
        Map<String, Object?> reply;
        if (req['type'] == 'mobile.hello') {
          reply = {
            'runtimeCapabilities': [mobileWorkspaceGitBranchManageCapability],
          };
        } else if (req['type'] == 'mobile.workspaceGit.branchMutate') {
          wire = _result(
            wire,
            Map<String, Object?>.from(req['payload'] as Map),
          );
          reply = wrong ? {...wire, 'instanceId': 'foreign'} : wire;
        } else {
          reply = wire;
        }
        socket.add(jsonEncode({'id': req['id'], 'ok': true, 'payload': reply}));
      });
    });
    final client = await MobileRuntimeClient.connect(
      'ws://${server.address.address}:${server.port}',
    );
    addTearDown(client.dispose);
    expect(client.supportsWorkspaceGitBranchManage, isFalse);
    await expectLater(
      client.loadWorkspaceGitBranches('ws'),
      throwsUnsupportedError,
    );
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    expect(client.supportsWorkspaceGitBranchManage, isTrue);
    final before = await client.loadWorkspaceGitBranches('ws');
    final count = requests.length;
    await expectLater(
      client.mutateWorkspaceGitBranch(
        before,
        MobileLocalBranchAction.delete,
        before.find('feature/unmerged')!,
      ),
      throwsArgumentError,
    );
    expect(requests, hasLength(count));
    final after = await client.mutateWorkspaceGitBranch(
      before,
      MobileLocalBranchAction.create,
      before.find('feature/old')!,
      newBranch: 'feature/new',
    );
    expect(after.find('feature/new')?.oid, _older);
    expect(requests.last['payload'], {
      'workspaceId': 'ws',
      'expectedProjectId': 'p',
      'expectedInstanceId': 'instance',
      'expectedBranch': 'main',
      'expectedHeadOid': _head,
      'sourceBranch': 'feature/old',
      'sourceOid': _older,
      'action': 'create',
      'newBranch': 'feature/new',
      'confirmed': true,
    });
    wrong = true;
    await expectLater(
      client.mutateWorkspaceGitBranch(
        after,
        MobileLocalBranchAction.rename,
        after.find('feature/new')!,
        newBranch: 'feature/renamed',
      ),
      throwsStateError,
    );
  });
}
