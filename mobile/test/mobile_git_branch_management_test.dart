import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_read_only_branches.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_creation_result.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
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
  List<Map<String, Object?>>? remoteItems,
  bool remoteTruncated = false,
}) => {
  'workspaceId': 'ws',
  'projectId': 'p',
  'instanceId': instance,
  'branch': 'main',
  'headOid': _head,
  'operationInProgress': busy,
  'truncated': truncated,
  'remoteItems': ?remoteItems,
  if (remoteItems != null) 'remoteTruncated': remoteTruncated,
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
  final old =
      (action == 'track'
              ? List<Map<String, Object?>>.from(wire['remoteItems'] as List)
              : items)
          .singleWhere((item) => item['name'] == source);
  if (action != 'create' && action != 'track') {
    items.removeWhere((item) => item['name'] == source);
  }
  if (destination != null) {
    items.add({
      ..._row(destination, oid, merged: old['merged'] == true),
      if (action == 'track') 'upstream': source,
    });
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
    implements
        MobileWorkspaceGitBranchManageClient,
        MobileProjectBranchFavoritesClient {
  Map<String, Object?> wire = _wire();

  bool get supportsCommittedAiReview => false;
  bool supported = true;
  bool fail = false;
  final mutations = <Map<String, Object?>>[];
  int loads = 0;
  bool favoritesSupported = false;
  bool favoritesConflict = false;
  List<String> favorites = ['desktop-only'];
  int favoriteWrites = 0;
  Completer<MobileProjectBranchFavorites>? deferredFavorites;
  Completer<MobileLocalBranchCatalog>? deferredCatalog;

  @override
  bool get supportsProjectGitFavorites => favoritesSupported;

  @override
  Future<MobileProjectBranchFavorites> loadProjectGitFavorites(
    String projectId,
  ) async {
    expect(projectId, 'p');
    if (deferredFavorites case final pending?) return pending.future;
    return MobileProjectBranchFavorites(
      scopeKey: '["p",null]',
      branches: List.of(favorites),
    );
  }

  @override
  Future<MobileProjectBranchFavorites> compareAndSetProjectGitFavorites({
    required String projectId,
    required MobileProjectBranchFavorites expected,
    required List<String> value,
  }) async {
    favoriteWrites++;
    expect(projectId, 'p');
    expect(expected.scopeKey, '["p",null]');
    expect(expected.branches, favorites);
    if (favoritesConflict) throw StateError('Concurrent update');
    favorites = List.of(value);
    return loadProjectGitFavorites(projectId);
  }

  @override
  bool get supportsWorkspaceGitBranchManage => supported;

  @override
  Future<MobileLocalBranchCatalog> loadWorkspaceGitBranches(
    String workspaceId,
  ) async {
    loads++;
    expect(workspaceId, 'ws');
    if (deferredCatalog case final pending?) return pending.future;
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

class _RemoteClient extends _Client
    implements MobileWorkspaceGitBranchRemoteClient {
  _RemoteClient() {
    wire = {
      ..._wire(
        items: [
          _row('main', _head, held: true),
          {..._row('feature/old', _older), 'upstream': 'origin/topic'},
        ],
        remoteItems: [
          {..._row('origin/topic', _older, held: true), 'remote': true},
        ],
      ),
      'remoteActions': true,
    };
  }
  bool reject = false;
  bool redirectCurrentPull = false;
  bool advanceCurrentPull = false;
  final reviews = <Map<String, Object?>>[];
  final applied = <Map<String, Object?>>[];
  @override
  bool get supportsWorkspaceGitBranchRemote => true;
  @override
  Future<MobileGitBranchRemoteReview> reviewWorkspaceGitBranchRemote(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    MobileGitBranchRemoteAction action,
  ) async {
    final request = MobileGitBranchRemoteReview.request(
      observed,
      source,
      action,
    );
    reviews.add(request);
    final plan = {
      'workspaceId': observed.workspaceId,
      'projectId': observed.projectId,
      'instanceId': observed.instanceId,
      'expectedBranch': observed.branch,
      'expectedHeadOid': observed.headOid,
      'sourceBranch': source.name,
      'sourceOid': source.oid,
      'sourceRemote': source.remote,
      'action': action.name,
      'remote': 'origin',
      'remoteBranch': 'topic',
      'publish': false,
      'targetWorkspaceId': action == MobileGitBranchRemoteAction.pull
          ? source.workspaceId
          : null,
      'targetWorkspaceName': action == MobileGitBranchRemoteAction.pull
          ? source.workspaceName
          : null,
      'targetInstanceId':
          action == MobileGitBranchRemoteAction.pull &&
              source.workspaceId != null
          ? (redirectCurrentPull ? 'replacement-instance' : observed.instanceId)
          : null,
    };
    return MobileGitBranchRemoteReview.fromJson(plan, observed, source, action);
  }

  @override
  Future<String?> applyWorkspaceGitBranchRemote(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    MobileGitBranchRemoteAction action,
    MobileGitBranchRemoteReview review,
  ) async {
    applied.add(review.plan);
    if (reject) throw StateError('Remote moved');
    if (action == MobileGitBranchRemoteAction.deleteRemote) {
      wire = {...wire, 'remoteItems': <Map<String, Object?>>[]};
      return review.verifyReceipt({'plan': review.plan, 'resultOid': null});
    }
    if (action == MobileGitBranchRemoteAction.pull &&
        source.name == observed.branch &&
        advanceCurrentPull) {
      wire = {
        ...wire,
        'headOid': _unmerged,
        'items': (wire['items'] as List).map((item) {
          final row = Map<String, Object?>.from(item as Map);
          return row['name'] == source.name ? {...row, 'oid': _unmerged} : row;
        }).toList(),
      };
      return review.verifyReceipt({
        'plan': review.plan,
        'resultOid': _unmerged,
      });
    }
    return review.verifyReceipt({'plan': review.plan, 'resultOid': source.oid});
  }
}

class _WorktreeClient extends _Client
    implements MobileWorkspaceGitBranchWorktreeClient {
  _WorktreeClient() {
    wire = _wire(
      items: [
        _row('main', _head, held: true),
        {
          ..._row('feature/held', _older, held: true),
          'workspaceId': 'workspace-1',
          'workspaceName': 'Linked worktree',
        },
      ],
    );
  }
  bool stale = false;
  final resolved = <(String, String, String)>[];

  @override
  Future<WorkspaceSummary> resolveWorkspaceGitBranchWorktree(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch branch,
  ) async {
    resolved.add((observed.workspaceId, branch.name, branch.oid));
    if (stale) throw StateError('Worktree moved');
    return WorkspaceSummary(
      id: 'workspace-1',
      projectId: 'p',
      name: 'Linked worktree',
      branch: 'feature/held',
      path: '/fixture/held',
    );
  }
}

class _CreateWorktreeClient extends _Client
    implements MobileWorkspaceGitBranchCreateWorktreeClient {
  bool supportedWorktree = true;
  bool stale = false;
  bool wrongReceipt = false;
  final creations = <Map<String, Object?>>[];

  @override
  bool get supportsWorkspaceGitBranchWorktree => supportedWorktree;

  @override
  Future<WorkspaceCreationResult> createWorkspaceGitBranchWorktree(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
  ) async {
    creations.add(observed.reviewNewWorktree(source));
    if (stale) throw StateError('Branch moved');
    return WorkspaceCreationResult(
      workspace: WorkspaceSummary(
        id: 'new-worktree',
        projectId: 'p',
        name: source.name,
        path: '/fixture/new',
        branch: wrongReceipt ? 'foreign' : source.name,
        reusesExistingBranch: true,
      ),
      steps: [],
    );
  }
}

class _RemoteWorktreeClient extends _Client
    implements MobileWorkspaceGitRemoteWorktreeClient {
  _RemoteWorktreeClient() {
    wire = _wire(
      remoteItems: [
        {..._row('origin/topic', _older, held: true), 'remote': true},
      ],
    );
  }
  bool supportedWorktree = true;
  bool wrongReceipt = false;
  final creations = <Map<String, Object?>>[];

  @override
  bool get supportsWorkspaceGitRemoteWorktree => supportedWorktree;

  @override
  Future<WorkspaceCreationResult> createWorkspaceGitRemoteWorktree(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    String name,
  ) async {
    creations.add({
      ...observed.reviewRemoteWorktree(source, name),
      'branch': name,
    });
    return WorkspaceCreationResult(
      workspace: WorkspaceSummary(
        id: 'remote-worktree',
        projectId: 'p',
        name: name,
        path: '/fixture/remote',
        branch: name,
        sourceBranch: wrongReceipt ? 'origin/wrong' : source.name,
      ),
      steps: [],
    );
  }
}

class _CheckoutClient extends _Client
    implements MobileWorkspaceGitRemoteCheckoutClient {
  _CheckoutClient() {
    wire = _wire(
      remoteItems: [
        {..._row('origin/topic', _older, held: true), 'remote': true},
      ],
    );
  }
  bool wrongReceipt = false;
  bool reviewUnavailable = false;
  int reviews = 0;
  final checkouts = <Map<String, Object?>>[];

  @override
  bool get supportsWorkspaceGitRemoteCheckout => true;

  @override
  Future<MobileGitRemoteCheckoutReview> reviewWorkspaceGitRemoteCheckout(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
  ) async {
    reviews++;
    if (reviewUnavailable) throw StateError('Dirty working tree');
    return MobileGitRemoteCheckoutReview.fromJson(
      {
        ...MobileGitRemoteCheckoutReview.request(observed, source),
        'remote': 'origin',
        'localBranch': 'topic',
      },
      observed,
      source,
    );
  }

  @override
  Future<WorkspaceSummary> checkoutWorkspaceGitRemoteBranch(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    MobileGitRemoteCheckoutReview review,
  ) async {
    checkouts.add(review.plan);
    final result = review.verifyReceipt({
      'plan': review.plan,
      'headOid': wrongReceipt ? _unmerged : _older,
      'upstream': 'origin/topic',
      'workspace': {
        'id': 'ws',
        'projectId': 'p',
        'instanceId': 'instance',
        'name': 'Example worktree',
        'path': '/repo/worktree',
        'branch': 'topic',
        'status': 'active',
      },
    });
    wire = {
      ...wire,
      'branch': 'topic',
      'headOid': _older,
      'items': [
        _row('main', _head),
        {..._row('topic', _older, held: true), 'upstream': 'origin/topic'},
      ],
    };
    return result;
  }
}

class _ReadOnlyBranchClient extends _Client
    implements MobileWorkspaceReadOnlyBranchClient {
  bool readOnlySupported = true;
  Object? managementError;
  Object? readOnlyError;
  int readOnlyLoads = 0;
  Completer<List<MobileReadOnlyLocalBranch>>? pendingReadOnly;

  @override
  bool get supportsWorkspaceReadOnlyBranches => readOnlySupported;

  @override
  Future<MobileLocalBranchCatalog> loadWorkspaceGitBranches(
    String workspaceId,
  ) async {
    if (managementError case final error?) {
      expect(workspaceId, 'ws');
      loads++;
      throw error;
    }
    return super.loadWorkspaceGitBranches(workspaceId);
  }

  @override
  Future<List<MobileReadOnlyLocalBranch>> loadWorkspaceReadOnlyBranches(
    String workspaceId,
  ) async {
    expect(workspaceId, 'ws');
    readOnlyLoads++;
    if (readOnlyError case final error?) throw error;
    if (pendingReadOnly case final pending?) return pending.future;
    return [MobileReadOnlyLocalBranch(name: 'topic/read-only', oid: _older)];
  }
}

class _BrowserClient extends _Client implements MobileRuntimeClient {
  bool historyPaging = true;
  final historyRequests = <MobileGitSelectedBranch?>[];
  final compareRequests = <(String?, String)>[];

  @override
  bool get supportsCommittedAiReview => false;
  @override
  bool get supportsWorkspaceGitHistory => true;
  @override
  bool get supportsWorkspaceGitBranchHistory => true;
  @override
  bool get supportsWorkspaceGitHistoryPaging => historyPaging;
  @override
  bool get supportsWorkspaceGitIntegrate => false;
  @override
  bool get supportsWorkspaceGitCompare => true;
  @override
  bool get supportsWorkspaceGitRemoteCheckout => false;
  @override
  bool get supportsWorkspaceGitBranchWorktree => false;
  @override
  bool get supportsWorkspaceGitRemoteWorktree => false;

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
        terminalClientProvider('host').overrideWith((_) async => client),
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
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  testWidgets(
    'known Git state shows read-only local refs until verified refresh',
    (tester) async {
      final client = _ReadOnlyBranchClient()
        ..favoritesSupported = true
        ..managementError = MobileGitBranchManagementState.fromHostState(
          StateError(
            'Registered branch differs from Git HEAD; refresh workspace',
          ),
        );
      await _mount(tester, client);
      expect(client.loads, 1);
      expect(client.readOnlyLoads, 1);
      expect(find.text('Local branches · Read-only'), findsOneWidget);
      expect(find.text('topic/read-only'), findsOneWidget);
      expect(find.text('New branch from HEAD'), findsNothing);
      expect(find.byTooltip('Actions for topic/read-only'), findsNothing);
      expect(find.byTooltip('Favorite topic/read-only'), findsNothing);
      expect(client.mutations, isEmpty);
      expect(client.favoriteWrites, 0);
      await _filter(tester, 'no match');
      expect(find.text('No matching local branches'), findsOneWidget);
      await _filter(tester, 'topic');
      expect(find.text('topic/read-only'), findsOneWidget);
      await _filter(tester, '');
      client.managementError = null;
      await _tap(tester, find.byTooltip('Refresh branches'));
      expect(client.loads, 2);
      expect(client.readOnlyLoads, 1);
      expect(find.text('Local branches · Read-only'), findsNothing);
      expect(find.text('topic/read-only'), findsNothing);
      final create = find.widgetWithText(FilledButton, 'New branch from HEAD');
      expect(tester.widget<FilledButton>(create).onPressed, isNotNull);
      expect(client.mutations, isEmpty);
    },
  );

  testWidgets('a malformed read-only receipt never unlocks management', (
    tester,
  ) async {
    final client = _ReadOnlyBranchClient()
      ..managementError = MobileGitBranchManagementState.fromHostState(
        StateError('Select a workspace with an attached branch'),
      )
      ..readOnlyError = const FormatException('Wrong ref scope');
    await _mount(tester, client);
    expect(client.readOnlyLoads, 1);
    expect(find.text('Local branches · Read-only'), findsNothing);
    expect(find.text('topic/read-only'), findsNothing);
    expect(find.text('New branch from HEAD'), findsNothing);
    expect(find.text('Refresh branch list'), findsOneWidget);
    expect(client.mutations, isEmpty);
  });

  testWidgets('an authorization failure does not read another surface', (
    tester,
  ) async {
    final client = _ReadOnlyBranchClient()
      ..managementError = StateError('Unauthorized');
    await _mount(tester, client);
    expect(client.readOnlyLoads, 0);
    expect(find.text('Local branches · Read-only'), findsNothing);
    expect(find.text('Refresh branch list'), findsOneWidget);
    expect(client.mutations, isEmpty);
  });

  testWidgets('a late read-only result from a replaced Host is discarded', (
    tester,
  ) async {
    final original = _ReadOnlyBranchClient()
      ..managementError = MobileGitBranchManagementState.fromHostState(
        StateError('Finish the Git operation in the linked worktree'),
      )
      ..pendingReadOnly = Completer<List<MobileReadOnlyLocalBranch>>();
    final replacement = _ReadOnlyBranchClient();
    MobileWorkspaceClient active = original;
    final container = ProviderContainer(
      overrides: [
        workspaceClientProvider('host').overrideWith((_) async => active),
      ],
    );
    addTearDown(container.dispose);
    addTearDown(original.dispose);
    addTearDown(replacement.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(
          home: WorkspaceGitBranchManagerScreen(
            hostId: 'host',
            workspaceId: 'ws',
          ),
        ),
      ),
    );
    await tester.pump();
    expect(original.readOnlyLoads, 1);
    active = replacement;
    container.invalidate(workspaceClientProvider('host'));
    await tester.pump();
    original.pendingReadOnly!.complete([
      MobileReadOnlyLocalBranch(name: 'retired-branch', oid: _older),
    ]);
    await tester.pumpAndSettle();
    expect(find.text('retired-branch'), findsNothing);
    expect(find.text('Local branches · Read-only'), findsNothing);
    await _tap(tester, find.byTooltip('Refresh branches'));
    expect(replacement.loads, 1);
    expect(replacement.readOnlyLoads, 0);
    expect(find.text('feature/old'), findsOneWidget);
  });

  test(
    'legacy Host scope-local ref read has no writable catalog or wire changes',
    () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      final seen = <Map<String, Object?>>[];
      var error = 'Registered branch differs from Git HEAD; refresh workspace';
      Map<String, Object?> history = {
        'branch': 'main',
        'branchScope': 'local',
        'commits': [
          {'id': _head},
        ],
        'refs': [
          {'name': 'main', 'commitId': _head, 'remote': false},
          {'name': 'topic/second', 'commitId': _older, 'remote': false},
        ],
      };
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
          seen.add(req);
          final id = req['id'];
          socket.add(
            jsonEncode(switch (req['type']) {
              'mobile.hello' => {
                'id': id,
                'ok': true,
                'payload': {
                  'runtimeCapabilities': [
                    mobileWorkspaceGitBranchManageCapability,
                    mobileWorkspaceGitHistoryCapability,
                    mobileWorkspaceGitBranchHistoryCapability,
                  ],
                },
              },
              'mobile.workspaceGit.branchList' => {
                'id': id,
                'ok': false,
                'error': error,
              },
              'mobile.workspaceGit.history' => {
                'id': id,
                'ok': true,
                'payload': history,
              },
              _ => {'id': id, 'ok': false, 'error': 'Unexpected RPC'},
            }),
          );
        });
      });
      final client = await MobileRuntimeClient.connect(
        'ws://${server.address.address}:${server.port}',
      );
      addTearDown(client.dispose);
      await client.authenticate(
        deviceId: 'fake-phone',
        deviceToken: 'fake-secret',
      );
      expect(client.supportsWorkspaceReadOnlyBranches, isTrue);
      await expectLater(
        client.loadWorkspaceGitBranches('ws'),
        throwsA(isA<MobileGitBranchManagementState>()),
      );
      final branches = await client.loadWorkspaceReadOnlyBranches('ws');
      expect(branches.map((item) => item.name), ['main', 'topic/second']);
      expect(seen.last['payload'], {
        'workspaceId': 'ws',
        'branchScope': 'local',
        'limit': 1,
      });
      error = 'Unauthorized';
      await expectLater(
        client.loadWorkspaceGitBranches('ws'),
        throwsStateError,
      );
      for (final invalid in [
        {...history, 'branchScope': 'all'},
        {...history, 'snapshot': <String, Object?>{}},
        {
          ...history,
          'commits': [
            {'id': 'broken-id'},
          ],
        },
        {
          ...history,
          'refs': [
            {'name': 'origin/topic', 'commitId': _older, 'remote': true},
          ],
        },
        {
          ...history,
          'refs': [
            {'name': 'topic', 'commitId': 'broken-id', 'remote': false},
          ],
        },
        {
          ...history,
          'refs': [
            {'name': 'topic', 'commitId': _head, 'remote': false},
            {'name': 'topic', 'commitId': _older, 'remote': false},
          ],
        },
      ]) {
        history = invalid;
        await expectLater(
          client.loadWorkspaceReadOnlyBranches('ws'),
          throwsFormatException,
        );
      }
      expect(seen.map((req) => req['type']).toSet(), {
        'mobile.hello',
        'status.get',
        'mobile.workspaceGit.branchList',
        'mobile.workspaceGit.history',
      });
    },
  );

  testWidgets('catalog actions do not wait for optional favorite request', (
    tester,
  ) async {
    final client = _Client()
      ..favoritesSupported = true
      ..deferredFavorites = Completer<MobileProjectBranchFavorites>();
    await _mount(tester, client);
    final create = find.widgetWithText(FilledButton, 'New branch from HEAD');
    expect(tester.widget<FilledButton>(create).onPressed, isNotNull);
    expect(find.byTooltip('Favorite feature/old'), findsNothing);
    client.deferredFavorites!.complete(
      MobileProjectBranchFavorites(
        scopeKey: '["p",null]',
        branches: ['feature/old'],
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(create).onPressed, isNotNull);
  });

  testWidgets(
    'branch revisit shows cached rows while fresh catalog blocks mutations',
    (tester) async {
      final client = _Client();
      await _mount(tester, client);
      client.deferredCatalog = Completer<MobileLocalBranchCatalog>();
      final navigator = tester.state<NavigatorState>(find.byType(Navigator));
      unawaited(
        navigator.push<void>(
          MaterialPageRoute(
            builder: (_) => const WorkspaceGitBranchManagerScreen(
              key: ValueKey('warm-branch-revisit'),
              hostId: 'host',
              workspaceId: 'ws',
            ),
          ),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.textContaining('Showing previous branches'), findsOneWidget);
      Finder inRevisit(Finder finder) => find.descendant(
        of: find.byKey(const ValueKey('warm-branch-revisit')),
        matching: finder,
      );
      final create = inRevisit(
        find.widgetWithText(FilledButton, 'New branch from HEAD'),
      );
      expect(tester.widget<FilledButton>(create).onPressed, isNull);
      await tester.enterText(inRevisit(_query), 'feature/old');
      await tester.pump();
      final row = inRevisit(
        find.byWidgetPredicate(
          (widget) => widget is Text && widget.data == 'feature/old',
        ),
      );
      expect(row, findsOneWidget);
      client.deferredCatalog!.complete(
        MobileLocalBranchCatalog.fromJson(client.wire),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('Showing previous branches'), findsNothing);
      expect(tester.widget<FilledButton>(create).onPressed, isNotNull);
      expect(row, findsOneWidget);
    },
  );

  Map<String, Object?> currentPullWire({
    String upstream = 'origin/topic',
    String instance = 'instance',
    bool remoteActions = true,
  }) => {
    ..._wire(
      items: [
        {
          ..._row('main', _head, held: true),
          'upstream': upstream,
          'workspaceId': 'ws',
          'workspaceName': 'Example worktree',
        },
        {..._row('feature/old', _older), 'upstream': 'origin/other'},
      ],
      remoteItems: [
        {..._row('origin/topic', _older, held: true), 'remote': true},
        {..._row('origin/other', _unmerged, held: true), 'remote': true},
      ],
    ),
    'instanceId': instance,
    'remoteActions': remoteActions,
  };

  testWidgets(
    'remote row pulls only the current upstream, confirms and updates current HEAD',
    (tester) async {
      final client = _RemoteClient()
        ..wire = currentPullWire()
        ..advanceCurrentPull = true;
      await _mount(tester, client);
      await _tap(tester, find.widgetWithText(ChoiceChip, 'Remote'));
      await _tap(tester, find.byTooltip('Actions for remote origin/other'));
      final disabled = tester.widget<PopupMenuItem<String>>(
        find.widgetWithText(PopupMenuItem<String>, 'Pull into Current Branch'),
      );
      expect(disabled.enabled, isFalse);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
      await _tap(tester, find.text('Pull into Current Branch'));
      expect(find.text('Current HEAD: $_head'), findsOneWidget);
      expect(
        find.textContaining('Fetch the latest tip of origin/topic'),
        findsOneWidget,
      );
      expect(client.reviews.single['sourceBranch'], 'main');
      expect(client.reviews.single['sourceOid'], _head);
      expect(client.reviews.single['sourceRemote'], isFalse);
      expect(client.applied, isEmpty);
      await _tap(tester, find.text('Cancel'));
      expect(client.applied, isEmpty);
      await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
      await _tap(tester, find.text('Pull into Current Branch'));
      await _tap(
        tester,
        find.widgetWithText(FilledButton, 'Pull into Current Branch'),
      );
      expect(client.applied.single['targetWorkspaceId'], 'ws');
      expect(client.applied.single['targetInstanceId'], 'instance');
      expect(client.applied.single['remoteBranch'], 'topic');
      expect(
        find.text(
          'Pulled origin/topic into main · ${_unmerged.substring(0, 12)}.',
        ),
        findsOneWidget,
      );
      expect(
        find.text('Current: main · ${_unmerged.substring(0, 12)}'),
        findsOneWidget,
      );
      expect(client.mutations, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('current pull refuses stale upstream mapping before apply', (
    tester,
  ) async {
    final client = _RemoteClient()..wire = currentPullWire();
    await _mount(tester, client);
    await _tap(tester, find.widgetWithText(ChoiceChip, 'Remote'));
    await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
    await _tap(tester, find.text('Pull into Current Branch'));
    client.wire = currentPullWire(upstream: 'origin/other');
    await _tap(
      tester,
      find.widgetWithText(FilledButton, 'Pull into Current Branch'),
    );
    expect(client.applied, isEmpty);
    expect(
      find.textContaining('Remote branch operation not confirmed'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('current pull rejects a replacement workspace in Host review', (
    tester,
  ) async {
    final client = _RemoteClient()
      ..wire = currentPullWire()
      ..redirectCurrentPull = true;
    await _mount(tester, client);
    await _tap(tester, find.widgetWithText(ChoiceChip, 'Remote'));
    await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
    await _tap(tester, find.text('Pull into Current Branch'));
    expect(find.text('Pull into Current Branch?'), findsNothing);
    expect(
      find.textContaining('Branch remote operation unavailable'),
      findsOneWidget,
    );
    expect(client.applied, isEmpty);
    expect(tester.takeException(), isNull);
  });

  test(
    'current upstream pull requires a complete active-worktree branch catalog',
    () {
      final wire = currentPullWire();
      final catalog = MobileLocalBranchCatalog.fromJson(wire);
      final remote = catalog.find('origin/topic', remote: true)!;
      expect(catalog.currentUpstreamPullSource(remote)?.name, 'main');
      expect(
        catalog.currentUpstreamPullSource(
          catalog.find('origin/other', remote: true)!,
        ),
        isNull,
      );
      for (final changed in [
        {...wire, 'remoteTruncated': true},
        {...wire, 'truncated': true},
        {...wire, 'operationInProgress': true},
        {...wire, 'remoteActions': false},
        currentPullWire(upstream: 'origin/other'),
      ]) {
        expect(
          MobileLocalBranchCatalog.fromJson(changed)
              .currentUpstreamPullSource(remote),
          isNull,
        );
      }
    },
  );

  testWidgets(
    'remote checkout reviews exact branch, cancel does not switch, success refreshes local branch',
    (tester) async {
      final client = _CheckoutClient();
      await _mount(tester, client);
      await _tap(tester, find.text('Remote'));
      await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
      await _tap(tester, find.text('Checkout Remote Branch'));
      expect(find.text('New local branch: topic'), findsOneWidget);
      expect(find.text('Commit: $_older'), findsOneWidget);
      await _tap(tester, find.text('Cancel'));
      expect(client.checkouts, isEmpty);
      await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
      await _tap(tester, find.text('Checkout Remote Branch'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Checkout'));
      expect(client.reviews, 2);
      expect(client.checkouts.single['sourceOid'], _older);
      expect(client.checkouts.single['expectedHeadOid'], _head);
      expect(
        find.text('Checked out topic tracking origin/topic.'),
        findsOneWidget,
      );
      expect(find.byKey(const ValueKey('local-branch-topic')), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'remote checkout refuses unavailable review and wrong receipt without retry',
    (tester) async {
      final client = _CheckoutClient()..reviewUnavailable = true;
      await _mount(tester, client);
      await _tap(tester, find.text('Remote'));
      await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
      await _tap(tester, find.text('Checkout Remote Branch'));
      expect(
        find.textContaining('Remote checkout unavailable'),
        findsOneWidget,
      );
      expect(client.checkouts, isEmpty);
      client.reviewUnavailable = false;
      client.wrongReceipt = true;
      await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
      await _tap(tester, find.text('Checkout Remote Branch'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Checkout'));
      expect(client.checkouts, hasLength(1));
      expect(find.textContaining('Checkout not confirmed'), findsOneWidget);
      expect(find.byTooltip('Actions for remote origin/topic'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  test(
    'remote checkout plan validates source, destination and workspace instance',
    () {
      final catalog = MobileLocalBranchCatalog.fromJson(
        _wire(
          remoteItems: [
            {..._row('origin/topic', _older, held: true), 'remote': true},
          ],
        ),
      );
      final source = catalog.find('origin/topic', remote: true)!;
      final plan = {
        ...MobileGitRemoteCheckoutReview.request(catalog, source),
        'remote': 'origin',
        'localBranch': 'topic',
      };
      final review = MobileGitRemoteCheckoutReview.fromJson(
        plan,
        catalog,
        source,
      );
      expect(review.localBranch, 'topic');
      expect(
        () => MobileGitRemoteCheckoutReview.fromJson(
          {...plan, 'sourceOid': _unmerged},
          catalog,
          source,
        ),
        throwsFormatException,
      );
      expect(
        () => MobileGitRemoteCheckoutReview.fromJson(
          {...plan, 'localBranch': 'other'},
          catalog,
          source,
        ),
        throwsFormatException,
      );
      expect(
        () => review.verifyReceipt({
          'plan': plan,
          'headOid': _older,
          'upstream': 'origin/topic',
          'workspace': {
            'id': 'ws',
            'projectId': 'p',
            'instanceId': 'wrong',
            'name': 'Test',
            'path': '/repo',
            'branch': 'topic',
          },
        }),
        throwsStateError,
      );
    },
  );

  testWidgets('review selected branch push and pull independently of HEAD', (
    tester,
  ) async {
    final client = _RemoteClient();
    await _mount(tester, client);
    await _filter(tester, 'old');
    await _tap(tester, find.byTooltip('Actions for feature/old'));
    await _tap(tester, find.text('Push branch'));
    expect(find.text('Remote: origin'), findsOneWidget);
    expect(find.text('Remote branch: topic'), findsOneWidget);
    expect(client.applied, isEmpty);
    await _tap(tester, find.widgetWithText(FilledButton, 'Push branch'));
    expect(client.applied.single['sourceOid'], _older);
    expect(client.applied.single['expectedHeadOid'], _head);
    expect(find.text('Pushed feature/old to origin/topic.'), findsOneWidget);
    await _tap(tester, find.byTooltip('Actions for feature/old'));
    await _tap(tester, find.text('Pull branch'));
    expect(
      find.textContaining('No checkout or changes to the current worktree.'),
      findsOneWidget,
    );
    await _tap(tester, find.widgetWithText(FilledButton, 'Pull branch'));
    expect(client.applied.last['action'], 'pull');
    expect(client.applied.last['sourceBranch'], 'feature/old');
    expect(client.mutations, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'remote deletion reviews exact commit, supports cancel and stale failure',
    (tester) async {
      final client = _RemoteClient();
      await _mount(tester, client);
      await _tap(tester, find.widgetWithText(ChoiceChip, 'Remote'));
      await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
      await _tap(tester, find.text('Delete remote branch'));
      expect(client.reviews.single['sourceOid'], _older);
      expect(find.textContaining('Permanently remove'), findsOneWidget);
      await _tap(tester, find.text('Cancel'));
      expect(client.applied, isEmpty);
      await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
      await _tap(tester, find.text('Delete remote branch'));
      client.reject = true;
      await _tap(
        tester,
        find.widgetWithText(FilledButton, 'Delete remote branch'),
      );
      expect(client.applied.single['sourceBranch'], 'origin/topic');
      expect(
        find.text(
          'Remote branch operation not confirmed. Refresh and review before retrying.',
        ),
        findsOneWidget,
      );
      expect(client.mutations, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  test('selected branch remote review rejects redirected target and mismatched receipt', () async {
    final client = _RemoteClient();
    addTearDown(client.dispose);
    final observed = MobileLocalBranchCatalog.fromJson(client.wire);
    final source = observed.find('feature/old')!;
    final plan = await client.reviewWorkspaceGitBranchRemote(
      observed,
      source,
      MobileGitBranchRemoteAction.push,
    );
    expect(
      () => MobileGitBranchRemoteReview.fromJson(
        {...plan.plan, 'remoteBranch': 'main'},
        observed,
        source,
        MobileGitBranchRemoteAction.push,
      ),
      throwsFormatException,
    );
    expect(
      () => plan.verifyReceipt({'plan': plan.plan, 'resultOid': _head}),
      throwsStateError,
    );
    expect(
      () => plan.verifyReceipt({
        'plan': {...plan.plan, 'remote': 'evil'},
        'resultOid': _older,
      }),
      throwsStateError,
    );
  });

  testWidgets(
    'open matching worktree from branch menu without mutating the current branch',
    (tester) async {
      final client = _WorktreeClient()
        ..tabs = [fakeTab(id: 'linked-tab', title: 'Linked terminal')];
      await _mount(tester, client);
      await _filter(tester, 'held');
      await _tap(tester, find.byTooltip('Actions for feature/held'));
      await _tap(tester, find.text('Open existing worktree'));
      final screen = tester.widget<WorkspaceTabsScreen>(
        find.byType(WorkspaceTabsScreen),
      );
      expect(screen.workspace.id, 'workspace-1');
      expect(screen.workspace.branch, 'feature/held');
      expect(client.resolved.single, ('ws', 'feature/held', _older));
      expect(client.mutations, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'changed destination remains on branch list with a refresh notice',
    (tester) async {
      final client = _WorktreeClient()..stale = true;
      await _mount(tester, client);
      await _filter(tester, 'held');
      await _tap(tester, find.byTooltip('Actions for feature/held'));
      await _tap(tester, find.text('Open existing worktree'));
      expect(find.byType(WorkspaceTabsScreen), findsNothing);
      expect(
        find.text('Worktree changed or is unavailable. Refresh branches.'),
        findsOneWidget,
      );
      expect(client.resolved.single, ('ws', 'feature/held', _older));
      expect(client.mutations, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('remote worktree reviews editable tracking branch and opens it', (
    tester,
  ) async {
    final client = _RemoteWorktreeClient()
      ..tabs = [fakeTab(id: 'new-tab', title: 'Remote terminal')];
    await _mount(tester, client);
    await _tap(tester, find.widgetWithText(ChoiceChip, 'Remote'));
    await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
    await _tap(tester, find.text('Open in new worktree'));
    expect(tester.widget<TextField>(_branchName).controller?.text, 'topic');
    expect(find.text('Source: origin/topic'), findsOneWidget);
    expect(find.text(_older), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(client.creations, isEmpty);
    await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
    await _tap(tester, find.text('Open in new worktree'));
    await tester.enterText(_branchName, 'feature/old');
    await tester.pumpAndSettle();
    final create = find.widgetWithText(FilledButton, 'Create worktree');
    expect(tester.widget<FilledButton>(create).onPressed, isNull);
    await tester.enterText(_branchName, 'local/topic');
    await tester.pumpAndSettle();
    await _tap(tester, create);
    final screen = tester.widget<WorkspaceTabsScreen>(
      find.byType(WorkspaceTabsScreen),
    );
    expect(screen.workspace.id, 'remote-worktree');
    expect(screen.workspace.branch, 'local/topic');
    expect(screen.workspace.sourceBranch, 'origin/topic');
    expect(client.creations.single, {
      'workspaceId': 'ws',
      'instanceId': 'instance',
      'currentBranch': 'main',
      'headOid': _head,
      'targetOid': _older,
      'remoteSource': 'origin/topic',
      'branch': 'local/topic',
    });
    expect(client.mutations, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('remote worktree refuses wrong upstream receipt', (tester) async {
    final client = _RemoteWorktreeClient()..wrongReceipt = true;
    await _mount(tester, client);
    await _tap(tester, find.widgetWithText(ChoiceChip, 'Remote'));
    await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
    await _tap(tester, find.text('Open in new worktree'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Create worktree'));
    expect(find.byType(WorkspaceTabsScreen), findsNothing);
    expect(
      find.text('Worktree creation not confirmed. Refresh before retrying.'),
      findsOneWidget,
    );
    expect(client.creations, hasLength(1));
  });

  testWidgets('remote worktree action is hidden on older Host', (tester) async {
    final client = _RemoteWorktreeClient()..supportedWorktree = false;
    await _mount(tester, client);
    await _tap(tester, find.widgetWithText(ChoiceChip, 'Remote'));
    await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
    expect(find.text('Open in new worktree'), findsNothing);
    expect(client.creations, isEmpty);
  });

  test(
    'remote worktree review rejects local collision and incomplete catalog',
    () {
      final remote = {
        ..._row('origin/topic', _older, held: true),
        'remote': true,
      };
      final catalog = MobileLocalBranchCatalog.fromJson(
        _wire(remoteItems: [remote]),
      );
      final source = catalog.find('origin/topic', remote: true)!;
      expect(catalog.permitsRemoteWorktree(source, 'topic'), isTrue);
      expect(catalog.permitsRemoteWorktree(source, 'main'), isFalse);
      expect(catalog.permitsRemoteWorktree(source, 'feature/old'), isFalse);
      expect(catalog.permitsRemoteWorktree(source, 'bad name'), isFalse);
      final incomplete = MobileLocalBranchCatalog.fromJson(
        _wire(remoteItems: [remote], remoteTruncated: true),
      );
      expect(incomplete.canOpenRemoteWorktree(source), isFalse);
      final stale = MobileLocalBranchCatalog.fromJson(
        _wire(
          remoteItems: [
            {...remote, 'oid': _unmerged},
          ],
        ),
      );
      expect(stale.canOpenRemoteWorktree(source), isFalse);
    },
  );

  testWidgets('reviewed local worktree cancels, then opens a new workspace', (
    tester,
  ) async {
    final client = _CreateWorktreeClient()
      ..tabs = [fakeTab(id: 'new-tab', title: 'New terminal')];
    await _mount(tester, client);
    await _filter(tester, 'feature/old');
    await _tap(tester, find.byTooltip('Actions for feature/old'));
    await _tap(tester, find.text('Open in new worktree'));
    expect(find.text('Open in new worktree?'), findsOneWidget);
    expect(find.text('Branch: feature/old'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(client.creations, isEmpty);
    await _tap(tester, find.byTooltip('Actions for feature/old'));
    await _tap(tester, find.text('Open in new worktree'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Create worktree'));
    final screen = tester.widget<WorkspaceTabsScreen>(
      find.byType(WorkspaceTabsScreen),
    );
    expect(screen.workspace.id, 'new-worktree');
    expect(screen.workspace.branch, 'feature/old');
    expect(client.creations.single, {
      'workspaceId': 'ws',
      'instanceId': 'instance',
      'currentBranch': 'main',
      'headOid': _head,
      'targetOid': _older,
    });
    expect(client.mutations, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'worktree entry is unavailable for held branches or older hosts',
    (tester) async {
      final client = _CreateWorktreeClient();
      await _mount(tester, client);
      await _filter(tester, 'feature/held');
      await _tap(tester, find.byTooltip('Actions for feature/held'));
      expect(find.text('Open in new worktree'), findsNothing);
      await tester.tapAt(const Offset(5, 5));
      await tester.pumpAndSettle();
      client.supportedWorktree = false;
      await _filter(tester, 'feature/old');
      await _tap(tester, find.byTooltip('Actions for feature/old'));
      expect(find.text('Open in new worktree'), findsNothing);
      expect(client.creations, isEmpty);
    },
  );

  testWidgets('unconfirmed worktree creation requires refresh without retry', (
    tester,
  ) async {
    final client = _CreateWorktreeClient()..wrongReceipt = true;
    await _mount(tester, client);
    await _filter(tester, 'feature/old');
    await _tap(tester, find.byTooltip('Actions for feature/old'));
    await _tap(tester, find.text('Open in new worktree'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Create worktree'));
    expect(find.byType(WorkspaceTabsScreen), findsNothing);
    expect(
      find.text('Worktree creation not confirmed. Refresh before retrying.'),
      findsOneWidget,
    );
    expect(client.creations, hasLength(1));
  });

  test('new worktree review requires an exact eligible local branch', () {
    final catalog = MobileLocalBranchCatalog.fromJson(_wire());
    expect(catalog.canOpenNewWorktree(catalog.find('feature/old')!), isTrue);
    expect(
      catalog.canOpenNewWorktree(catalog.find('feature/unmerged')!),
      isTrue,
    );
    expect(catalog.canOpenNewWorktree(catalog.find('feature/held')!), isFalse);
    expect(catalog.canOpenNewWorktree(catalog.find('main')!), isFalse);
    final stale = MobileLocalBranchCatalog.fromJson(
      _wire(
        items: [
          _row('main', _head, held: true),
          _row('feature/old', _unmerged),
        ],
      ),
    );
    expect(stale.canOpenNewWorktree(catalog.find('feature/old')!), isFalse);
    final busy = MobileLocalBranchCatalog.fromJson(_wire(busy: true));
    expect(busy.canOpenNewWorktree(busy.find('feature/old')!), isFalse);
    final truncated = MobileLocalBranchCatalog.fromJson(_wire(truncated: true));
    expect(
      truncated.canOpenNewWorktree(truncated.find('feature/old')!),
      isFalse,
    );
  });

  test('worktree hints are only accepted on protected local branches', () {
    final invalid = _wire(
      items: [
        _row('main', _head, held: true),
        {
          ..._row('topic', _older),
          'workspaceId': 'wrong',
          'workspaceName': 'Wrong',
        },
      ],
    );
    expect(
      () => MobileLocalBranchCatalog.fromJson(invalid),
      throwsFormatException,
    );
    final client = _WorktreeClient();
    addTearDown(client.dispose);
    final branch = MobileLocalBranchCatalog.fromJson(client.wire)
        .find('feature/held')!;
    expect(branch.workspaceId, 'workspace-1');
    expect(branch.workspaceName, 'Linked worktree');
  });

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

  testWidgets(
    'shared favorites preserve desktop entries and conflict requires refresh',
    (tester) async {
      final client = _Client()..favoritesSupported = true;
      await _mount(tester, client);
      await _filter(tester, 'old');
      await _tap(tester, find.byTooltip('Favorite feature/old'));
      expect(client.favorites, ['desktop-only', 'feature/old']);
      await _tap(tester, find.text('Favorites'));
      expect(find.text('1 of 4 branches'), findsOneWidget);
      client.favoritesConflict = true;
      await _tap(tester, find.byTooltip('Remove favorite feature/old'));
      expect(
        find.text('Favorite change not confirmed. Refresh before retrying.'),
        findsOneWidget,
      );
      expect(client.favoriteWrites, 2);
      expect(client.mutations, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('favorites changed elsewhere appear without a refresh', (
    tester,
  ) async {
    final client = _Client()..favoritesSupported = true;
    await _mount(tester, client);
    await _filter(tester, 'old');
    expect(find.byTooltip('Favorite feature/old'), findsOneWidget);
    client.favorites = ['desktop-only', 'feature/old'];
    client.emitEvent('gitFavoritesChanged');
    await tester.pumpAndSettle();
    expect(find.byTooltip('Remove favorite feature/old'), findsOneWidget);
    expect(client.loads, 1);
    expect(client.favoriteWrites, 0);
  });

  testWidgets('remote ref history, comparison, favorites and tracking branch', (
    tester,
  ) async {
    final client = _BrowserClient()
      ..favoritesSupported = true
      ..wire = _wire(
        remoteItems: [
          {..._row('origin/topic', _older, held: true), 'remote': true},
        ],
      );
    await _mount(tester, client);
    await _tap(tester, find.text('Remote'));
    await _tap(tester, find.byTooltip('Favorite origin/topic'));
    expect(client.favorites, ['desktop-only', 'origin/topic']);
    await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
    expect(find.text('Delete merged branch'), findsNothing);
    expect(find.text('Checkout Remote Branch'), findsNothing);
    await _tap(tester, find.text('View branch history'));
    expect(client.historyRequests.single?.name, 'origin/topic');
    expect(client.historyRequests.single?.remote, true);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
    await _tap(tester, find.text('Compare with current HEAD'));
    expect(client.compareRequests.single, (_head, _older));
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await _tap(tester, find.byTooltip('Actions for remote origin/topic'));
    await _tap(tester, find.text('Create local tracking branch'));
    expect(tester.widget<TextField>(_branchName).controller!.text, 'topic');
    await _tap(
      tester,
      find.widgetWithText(FilledButton, 'Create tracking branch'),
    );
    expect(client.mutations.single['action'], 'track');
    expect(client.mutations.single['sourceBranch'], 'origin/topic');
    expect(client.mutations.single['sourceOid'], _older);
    expect(
      find.text(
        'Created topic tracking origin/topic. Current checkout unchanged.',
      ),
      findsOneWidget,
    );
    expect(find.byKey(const ValueKey('local-branch-topic')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  test('remote catalog isolates local identities and rejects unverified tracking receipts', () {
    final remoteRow = {
      ..._row('feature/old', _unmerged, held: true, merged: false),
      'remote': true,
    };
    final wire = _wire(remoteItems: [remoteRow]);
    final catalog = MobileLocalBranchCatalog.fromJson(wire);
    final remote = catalog.find('feature/old', remote: true)!;
    expect(catalog.find('feature/old')!.oid, _older);
    expect(remote.oid, _unmerged);
    expect(
      catalog.permits(MobileLocalBranchAction.rename, remote, newBranch: 'new'),
      isFalse,
    );
    expect(
      catalog.permits(MobileLocalBranchAction.track, remote, newBranch: 'new'),
      isTrue,
    );
    final payload = catalog.requestFor(
      MobileLocalBranchAction.track,
      remote,
      newBranch: 'new',
    );
    final receipt = _result(wire, payload);
    expect(
      catalog
          .verifyReceipt(
            receipt,
            MobileLocalBranchAction.track,
            remote,
            newBranch: 'new',
          )
          .find('new')
          ?.upstream,
      remote.name,
    );
    final malformed = {
      ...receipt,
      'items': [...(wire['items'] as List), _row('new', remote.oid)],
    };
    expect(
      () => catalog.verifyReceipt(
        malformed,
        MobileLocalBranchAction.track,
        remote,
        newBranch: 'new',
      ),
      throwsStateError,
    );
    final truncated = MobileLocalBranchCatalog.fromJson({
      ...wire,
      'remoteTruncated': true,
    });
    expect(
      truncated.permits(
        MobileLocalBranchAction.track,
        remote,
        newBranch: 'new',
      ),
      isFalse,
    );
    expect(
      () => MobileLocalBranchCatalog.fromJson({
        ...wire,
        'remoteItems': [remoteRow, remoteRow],
      }),
      throwsFormatException,
    );
  });

  test(
    'authenticated reviewed worktree RPC verifies the Host receipt',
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
          final req = jsonDecode(raw as String) as Map<String, Object?>;
          requests.add(req);
          final payload = Map<String, Object?>.from(req['payload'] as Map);
          final reply = switch (req['type']) {
            'mobile.hello' => {
              'runtimeCapabilities': [
                mobileWorkspaceGitBranchManageCapability,
                mobileWorkspaceGitBranchWorktreeCapability,
                mobileWorkspaceGitRemoteWorktreeCapability,
              ],
            },
            'workspace.createManaged' => {
              'reviewedExistingBranch': {
                ...Map<String, Object?>.from(
                  payload['reviewedExistingBranch'] as Map,
                ),
                if (wrong) 'targetOid': _unmerged,
              },
              'workspace': {
                'id': 'new-worktree',
                'projectId': 'p',
                'name': payload['branch'],
                'path': '/fixture/old',
                'branch': payload['branch'],
                'reusesExistingBranch': payload['reuseExistingBranch'],
                'sourceBranch': payload['sourceBranch'],
              },
              'setupReport': {'steps': []},
            },
            _ => _wire(),
          };
          socket.add(
            jsonEncode({'id': req['id'], 'ok': true, 'payload': reply}),
          );
        });
      });
      final client = await MobileRuntimeClient.connect(
        'ws://${server.address.address}:${server.port}',
      );
      addTearDown(client.dispose);
      final observed = MobileLocalBranchCatalog.fromJson(_wire());
      final branch = observed.find('feature/old')!;
      expect(client.supportsWorkspaceGitBranchWorktree, isFalse);
      await expectLater(
        client.createWorkspaceGitBranchWorktree(observed, branch),
        throwsUnsupportedError,
      );
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      expect(client.supportsWorkspaceGitBranchWorktree, isTrue);
      final result = await client.createWorkspaceGitBranchWorktree(
        observed,
        branch,
      );
      expect(result.workspace.id, 'new-worktree');
      expect(requests.last['type'], 'workspace.createManaged');
      expect(requests.last['payload'], {
        'projectId': 'p',
        'branch': 'feature/old',
        'reuseExistingBranch': true,
        'reviewedExistingBranch': observed.reviewNewWorktree(branch),
        'deferSetup': true,
      });
      expect(client.supportsWorkspaceGitRemoteWorktree, isTrue);
      final remoteCatalog = MobileLocalBranchCatalog.fromJson(
        _wire(
          remoteItems: [
            {..._row('origin/topic', _older, held: true), 'remote': true},
          ],
        ),
      );
      final remote = remoteCatalog.find('origin/topic', remote: true)!;
      final remoteResult = await client.createWorkspaceGitRemoteWorktree(
        remoteCatalog,
        remote,
        'custom/topic',
      );
      expect(remoteResult.workspace.sourceBranch, 'origin/topic');
      expect(requests.last['payload'], {
        'projectId': 'p',
        'branch': 'custom/topic',
        'sourceBranch': 'origin/topic',
        'reuseExistingBranch': false,
        'reviewedExistingBranch': remoteCatalog.reviewRemoteWorktree(
          remote,
          'custom/topic',
        ),
        'deferSetup': true,
      });
      wrong = true;
      await expectLater(
        client.createWorkspaceGitBranchWorktree(observed, branch),
        throwsStateError,
      );
      await expectLater(
        client.createWorkspaceGitRemoteWorktree(
          remoteCatalog,
          remote,
          'custom/topic',
        ),
        throwsStateError,
      );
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
