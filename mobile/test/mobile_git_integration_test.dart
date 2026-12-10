import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_integration.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_creation_result.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_refs_screen.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_integration_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

final _head = 'a' * 40;
final _target = 'b' * 40;
final _newHead = 'c' * 40;

Map<String, Object?> _wire({
  bool merging = false,
  bool conflict = false,
  bool dirty = false,
  String? head,
  String? action,
  String? outcome,
  bool preview = false,
}) => {
  'workspaceId': 'ws',
  'projectId': 'p',
  'instanceId': 'i',
  'snapshot': {
    'branch': 'main',
    'headOid': head ?? _head,
    'state': merging ? 'merge' : 'clean',
    'indexFingerprint': 'd' * 64,
    'mergeHeads': merging ? [_target] : <String>[],
    'conflicts': conflict ? ['src/file.txt'] : <String>[],
    'truncated': false,
    'clean': !merging && !dirty,
    'canFinish': merging && !conflict,
  },
  'action': ?action,
  'outcome': ?outcome,
  if (preview)
    'preview': {
      'path': 'src/file.txt',
      'workingDigest': 'e' * 64,
      'base': 'base',
      'ours': 'local content',
      'theirs': 'incoming content',
      'working': 'conflict markers',
    },
};

class _Client implements MobileRuntimeClient {
  Map<String, Object?> wire = _wire();
  bool fail = false;
  final requests = <Map<String, Object?>>[];

  @override
  bool get supportsWorkspaceGitIntegrate => true;
  @override
  bool get supportsWorkspaceGitCommitActions => true;
  @override
  bool get supportsWorkspaceGitHistoryMutate => true;
  @override
  bool get supportsWorkspaceGitTagHistory => false;
  @override
  bool get supportsWorkspaceGitArchive => false;
  List<String> remotes = [];

  final tags = <Map<String, Object?>>[
    {
      'name': 'v1',
      'objectOid': 'f' * 40,
      'commitOid': _head,
      'annotated': true,
    },
  ];
  Map<String, Object?> get _catalog => {
    'items': tags,
    'truncated': false,
    'remotes': remotes,
  };

  @override
  Future<MobileGitIntegrationState> loadWorkspaceGitTags(
    String workspaceId,
  ) async {
    expect(workspaceId, 'ws');
    return MobileGitIntegrationState.fromJson({...wire, 'tags': _catalog});
  }

  @override
  Future<WorkspaceCreationResult> createManagedWorkspaceAtCommit({
    required String projectId,
    required String branch,
    required String commitOid,
    String? name,
  }) async {
    requests.add({
      'action': 'createWorktree',
      'projectId': projectId,
      'branch': branch,
      'targetOid': commitOid,
    });
    if (fail) throw StateError('lost response');
    return WorkspaceCreationResult(
      workspace: WorkspaceSummary(
        id: 'new',
        projectId: projectId,
        name: branch,
        path: 'worktrees/$branch',
        branch: branch,
        sourceBranch: commitOid,
      ),
      steps: const [],
    );
  }

  @override
  Future<MobileGitIntegrationState> loadWorkspaceGitIntegration(
    String workspaceId, {
    String? relativePath,
  }) async {
    expect(workspaceId, 'ws');
    return MobileGitIntegrationState.fromJson(
      relativePath == null
          ? wire
          : _wire(merging: true, conflict: true, preview: true),
    );
  }

  @override
  Future<MobileGitIntegrationState> integrateWorkspaceGit(
    MobileGitIntegrationState observed,
    MobileGitIntegrationAction action,
    Map<String, Object?> extra,
  ) async {
    requests.add(observed.request(action, extra));
    if (fail) throw StateError('lost response');
    if (const {
      MobileGitIntegrationAction.createTag,
      MobileGitIntegrationAction.deleteTag,
      MobileGitIntegrationAction.createBranchAtCommit,
    }.contains(action)) {
      final deleting = action == MobileGitIntegrationAction.deleteTag;
      final creatingTag = action == MobileGitIntegrationAction.createTag;
      final object = deleting
          ? extra['objectOid']
          : creatingTag && extra['message'] != null
          ? '9' * 40
          : extra['targetOid'];
      if (deleting) tags.removeWhere((tag) => tag['name'] == extra['name']);
      if (creatingTag) {
        tags.add({
          'name': extra['name'],
          'objectOid': object,
          'commitOid': extra['targetOid'],
          'annotated': extra['message'] != null,
        });
      }
      return MobileGitIntegrationState.fromJson({
        ...wire,
        'action': action.name,
        'outcome': 'completed',
        'refReceipt': {
          'name': extra['name'],
          'objectOid': object,
          if (!deleting) 'targetOid': extra['targetOid'],
        },
        if (action != MobileGitIntegrationAction.createBranchAtCommit)
          'tags': _catalog,
      });
    }
    if (action == MobileGitIntegrationAction.pushTag ||
        action == MobileGitIntegrationAction.fetchTags) {
      if (action == MobileGitIntegrationAction.fetchTags) {
        tags.add({
          'name': 'downloaded',
          'objectOid': _target,
          'commitOid': _target,
          'annotated': false,
        });
      }
      return MobileGitIntegrationState.fromJson({
        ...wire,
        'action': action.name,
        'outcome': 'completed',
        'tags': _catalog,
        'remote': extra['remote'],
        'name': extra['name'],
        'objectOid': extra['objectOid'],
      });
    }
    wire = switch (action) {
      MobileGitIntegrationAction.reset => _wire(
        head: extra['targetOid'] as String,
        dirty: extra['resetMode'] != 'hard',
      ),
      MobileGitIntegrationAction.merge => _wire(merging: true, conflict: true),
      MobileGitIntegrationAction.resolve => _wire(merging: true),
      MobileGitIntegrationAction.abortMerge => _wire(),
      _ => _wire(head: _newHead),
    };
    return MobileGitIntegrationState.fromJson({
      ...wire,
      'action': action.name,
      'outcome': action == MobileGitIntegrationAction.merge
          ? 'conflict'
          : 'completed',
    });
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final _Client client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

Future<void> _mount(
  WidgetTester tester,
  _Client client, {
  MobileGitIntegrationTarget? target,
  Widget? screen,
}) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(client),
        ),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home:
            screen ??
            WorkspaceGitIntegrationScreen(
              hostId: 'host',
              workspaceId: 'ws',
              target: target,
            ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Finder _filled(String title) => find.widgetWithText(FilledButton, title);

MobileGitIntegrationTarget _branch(MobileGitIntegrationAction action) =>
    MobileGitIntegrationTarget(
      action: action,
      oid: _target,
      label: 'topic',
      branchName: 'topic',
    );

void main() {
  test(
    'snapshot rejects malformed merge state and binds full reviewed identity',
    () {
      final observed = MobileGitIntegrationState.fromJson(_wire());
      final request = observed.request(
        MobileGitIntegrationAction.merge,
        _branch(MobileGitIntegrationAction.merge).payload(),
      );
      expect(request['expected'], observed.snapshot.toJson());
      expect(request['expectedProjectId'], 'p');
      expect(request['expectedInstanceId'], 'i');
      expect(request['targetOid'], _target);
      expect(request['confirmed'], true);
      final broken = _wire(merging: true);
      (broken['snapshot'] as Map)['mergeHeads'] = [];
      expect(
        () => MobileGitIntegrationState.fromJson(broken),
        throwsFormatException,
      );
    },
  );

  testWidgets('mobile merge review, conflict preview, resolve and finish', (
    tester,
  ) async {
    final client = _Client();
    await _mount(
      tester,
      client,
      target: _branch(MobileGitIntegrationAction.merge),
    );
    await _tap(tester, _filled('Merge'));
    expect(find.text('Merge into main?'), findsOneWidget);
    expect(client.requests, isEmpty);
    await _tap(tester, find.widgetWithText(FilledButton, 'Merge').last);
    expect(client.requests.single['action'], 'merge');
    expect(find.text('Merge in progress'), findsOneWidget);
    await _tap(tester, find.text('src/file.txt'));
    await _tap(tester, find.text('Incoming'));
    expect(find.text('incoming content'), findsOneWidget);
    await _tap(tester, find.widgetWithText(OutlinedButton, 'Use incoming'));
    expect(client.requests, hasLength(1));
    await _tap(tester, _filled('Use incoming'));
    expect(client.requests.last['workingDigest'], 'e' * 64);
    expect(client.requests.last['choice'], 'theirs');
    await tester.enterText(find.byType(TextField), 'Merge topic');
    await tester.pumpAndSettle();
    await _tap(tester, _filled('Finish merge'));
    await _tap(tester, _filled('Finish merge').last);
    expect(client.requests.last['action'], 'finishMerge');
    expect(client.requests.last['message'], 'Merge topic');
    expect(find.text('Merge commit created.'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('dirty worktree cannot rebase and lost receipt never retries', (
    tester,
  ) async {
    final client = _Client()..wire = _wire(dirty: true);
    await _mount(
      tester,
      client,
      target: _branch(MobileGitIntegrationAction.rebase),
    );
    expect(tester.widget<FilledButton>(_filled('Rebase')).onPressed, isNull);
    client.wire = _wire();
    await _tap(tester, find.byTooltip('Refresh Git integration'));
    client.fail = true;
    await _tap(tester, _filled('Rebase'));
    await _tap(tester, _filled('Rebase').last);
    expect(client.requests, hasLength(1));
    expect(find.textContaining('not confirmed'), findsOneWidget);
    await _tap(tester, find.byTooltip('Refresh Git integration'));
    expect(_filled('Rebase'), findsNothing);
    expect(client.requests, hasLength(1));
  });

  testWidgets('cherry-picking a merge commit requires an explicit mainline', (
    tester,
  ) async {
    final client = _Client();
    final target = MobileGitIntegrationTarget(
      action: MobileGitIntegrationAction.cherryPick,
      oid: _target,
      label: 'Merge commit',
      parents: [_head, _newHead],
    );
    await _mount(tester, client, target: target);
    expect(
      tester.widget<FilledButton>(_filled('Cherry-pick')).onPressed,
      isNull,
    );
    await _tap(tester, find.text('Parent 2: $_newHead'));
    await _tap(tester, _filled('Cherry-pick'));
    await _tap(tester, _filled('Cherry-pick').last);
    expect(client.requests.single['mainline'], 2);
    expect(client.requests.single['targetOid'], _target);
    expect(tester.takeException(), isNull);
  });

  testWidgets('existing merge can be safely aborted after confirmation', (
    tester,
  ) async {
    final client = _Client()..wire = _wire(merging: true, conflict: true);
    await _mount(tester, client);
    await _tap(tester, find.widgetWithText(OutlinedButton, 'Abort merge'));
    expect(client.requests, isEmpty);
    await _tap(tester, _filled('Abort merge'));
    expect(client.requests.single['action'], 'abortMerge');
    expect(find.text('Merge aborted.'), findsOneWidget);
  });

  testWidgets('review revert creates inverse commit with explicit mainline', (
    tester,
  ) async {
    final client = _Client();
    final target = MobileGitIntegrationTarget(
      action: MobileGitIntegrationAction.revert,
      oid: _target,
      label: 'Merge commit',
      parents: [_head, _newHead],
    );
    await _mount(tester, client, target: target);
    expect(tester.widget<FilledButton>(_filled('Revert')).onPressed, isNull);
    await _tap(tester, find.text('Parent 1: $_head'));
    await _tap(tester, _filled('Revert'));
    expect(find.textContaining('without rewriting history'), findsOneWidget);
    await _tap(tester, _filled('Revert').last);
    expect(client.requests.single['action'], 'revert');
    expect(client.requests.single['mainline'], 1);
  });

  testWidgets(
    'tag search, annotated creation and exact object deletion on 320dp',
    (tester) async {
      final client = _Client();
      await _mount(
        tester,
        client,
        screen: WorkspaceGitRefsScreen(
          hostId: 'host',
          workspaceId: 'ws',
          targetOid: _target,
          targetLabel: 'Earlier commit',
        ),
      );
      await tester.enterText(
        find.widgetWithText(TextField, 'Tag name'),
        'release/v2',
      );
      await _tap(tester, find.text('Annotated tag'));
      await tester.enterText(
        find.widgetWithText(TextField, 'Tag message'),
        'Release two',
      );
      await tester.pumpAndSettle();
      await _tap(tester, _filled('Create tag'));
      expect(client.requests, isEmpty);
      await _tap(tester, _filled('Create tag').last);
      expect(client.requests.single['targetOid'], _target);
      expect(client.requests.single['message'], 'Release two');
      await tester.enterText(
        find.widgetWithText(TextField, 'Find tag or commit'),
        'release',
      );
      await tester.pumpAndSettle();
      expect(find.text('release/v2'), findsOneWidget);
      expect(find.text('v1'), findsNothing);
      await _tap(tester, find.byTooltip('Actions for tag release/v2'));
      await _tap(tester, find.text('Delete local tag'));
      await _tap(tester, _filled('Delete tag'));
      expect(client.requests.last['objectOid'], '9' * 40);
      expect(find.text('Deleted local tag release/v2.'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('exact branch from earlier commit is reviewed without checkout', (
    tester,
  ) async {
    final client = _Client()..wire = _wire(dirty: true);
    await _mount(
      tester,
      client,
      screen: WorkspaceGitRefsScreen(
        hostId: 'host',
        workspaceId: 'ws',
        mode: MobileGitRefMode.branch,
        targetOid: _target,
        targetLabel: 'Earlier commit',
      ),
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'Branch name'),
      'feature/from-old',
    );
    await tester.pumpAndSettle();
    await _tap(tester, _filled('Create branch'));
    await _tap(tester, _filled('Create branch').last);
    expect(client.requests.single['action'], 'createBranchAtCommit');
    expect(client.requests.single['targetOid'], _target);
    expect(find.textContaining('Current checkout unchanged'), findsOneWidget);
  });

  testWidgets(
    'managed worktree from exact commit opens a registered workspace',
    (tester) async {
      final client = _Client();
      await _mount(
        tester,
        client,
        screen: WorkspaceGitRefsScreen(
          hostId: 'host',
          workspaceId: 'ws',
          mode: MobileGitRefMode.worktree,
          targetOid: _target,
        ),
      );
      await tester.enterText(
        find.widgetWithText(TextField, 'Branch name'),
        'feature/worktree',
      );
      await tester.pumpAndSettle();
      await _tap(tester, _filled('Create worktree'));
      await _tap(tester, _filled('Create worktree').last);
      expect(client.requests.single, {
        'action': 'createWorktree',
        'projectId': 'p',
        'branch': 'feature/worktree',
        'targetOid': _target,
      });
      expect(
        find.text('Worktree created at the selected commit.'),
        findsOneWidget,
      );
      expect(find.text('Open worktree'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('reset mode review preserves edits and blocks dirty hard reset', (
    tester,
  ) async {
    final client = _Client()..wire = _wire(dirty: true);
    await _mount(
      tester,
      client,
      target: MobileGitIntegrationTarget(
        action: MobileGitIntegrationAction.reset,
        oid: _target,
        label: 'Earlier commit',
      ),
    );
    expect(find.text('Soft — keep staged'), findsOneWidget);
    await tester.scrollUntilVisible(
      find.text('Hard — replace tracked files'),
      120,
      scrollable: find
          .descendant(
            of: find.byType(ListView),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    await _tap(tester, find.text('Hard — replace tracked files'));
    await tester.scrollUntilVisible(
      _filled('Reset'),
      150,
      scrollable: find
          .descendant(
            of: find.byType(ListView),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    expect(tester.widget<FilledButton>(_filled('Reset')).onPressed, isNull);
    await tester.scrollUntilVisible(
      find.text('Mixed — keep working files'),
      -120,
      scrollable: find
          .descendant(
            of: find.byType(ListView),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    await _tap(tester, find.text('Mixed — keep working files'));
    await tester.scrollUntilVisible(
      _filled('Reset'),
      150,
      scrollable: find
          .descendant(
            of: find.byType(ListView),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    await _tap(tester, _filled('Reset'));
    expect(find.text('Reset main (mixed)?'), findsOneWidget);
    expect(client.requests, isEmpty);
    await _tap(tester, _filled('Reset').last);
    expect(client.requests.single['action'], 'reset');
    expect(client.requests.single['resetMode'], 'mixed');
    expect(client.requests.single['targetOid'], _target);
    expect(client.requests.single.containsKey('confirmHardReset'), isFalse);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hard reset requires explicit confirmation on clean worktree', (
    tester,
  ) async {
    final client = _Client();
    await _mount(
      tester,
      client,
      target: MobileGitIntegrationTarget(
        action: MobileGitIntegrationAction.reset,
        oid: _target,
        label: 'Earlier commit',
      ),
    );
    await tester.scrollUntilVisible(
      find.text('Hard — replace tracked files'),
      120,
      scrollable: find
          .descendant(
            of: find.byType(ListView),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    await _tap(tester, find.text('Hard — replace tracked files'));
    await tester.scrollUntilVisible(
      _filled('Reset'),
      150,
      scrollable: find
          .descendant(
            of: find.byType(ListView),
            matching: find.byType(Scrollable),
          )
          .first,
    );
    await _tap(tester, _filled('Reset'));
    expect(find.text('Reset main (hard)?'), findsOneWidget);
    expect(client.requests, isEmpty);
    await _tap(tester, _filled('Hard reset'));
    expect(client.requests.single['confirmHardReset'], true);
    expect(client.requests.single['resetMode'], 'hard');
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'large tag catalog builds only viewport rows and filters by name',
    (tester) async {
      final client = _Client();
      client.tags
        ..clear()
        ..addAll(
          List.generate(
            200,
            (i) => {
              'name': 'release-${i.toString().padLeft(3, '0')}',
              'objectOid': 'f' * 40,
              'commitOid': _head,
              'annotated': true,
            },
          ),
        );
      await _mount(
        tester,
        client,
        screen: const WorkspaceGitRefsScreen(hostId: 'host', workspaceId: 'ws'),
      );
      final list = find.byType(ListView);
      expect(list, findsOneWidget);
      final widget = tester.widget<ListView>(list);
      expect(widget.childrenDelegate, isA<SliverChildBuilderDelegate>());
      expect(
        widget.childrenDelegate.estimatedChildCount,
        greaterThanOrEqualTo(200),
      );
      final rows = find.byWidgetPredicate(
        (w) => w is ListTile && w.key.toString().contains('git-tag-release-'),
      );
      final initial = rows.evaluate().length;
      expect(initial, greaterThan(0));
      expect(initial, lessThan(30));
      final search = find.byWidgetPredicate(
        (w) => w is TextField && w.decoration?.hintText == 'Find tag or commit',
      );
      await tester.enterText(search, 'release-199');
      await tester.pumpAndSettle();
      expect(find.text('1 of 200 tags'), findsOneWidget);
      expect(find.byKey(const ValueKey('git-tag-release-199')), findsOneWidget);
      expect(find.byKey(const ValueKey('git-tag-release-000')), findsNothing);
      await tester.enterText(search, '');
      await tester.pumpAndSettle();
      final scrollable = find
          .descendant(of: list, matching: find.byType(Scrollable))
          .first;
      final position = tester.state<ScrollableState>(scrollable).position;
      final tail = find.byKey(const ValueKey('git-tag-release-199'));
      for (var i = 0; i < 12 && tail.evaluate().isEmpty; i++) {
        position.jumpTo(position.maxScrollExtent);
        await tester.pumpAndSettle();
      }
      expect(tail, findsOneWidget);
      expect(rows.evaluate().length, lessThan(30));
      expect(find.byTooltip('Actions for tag release-199'), findsOneWidget);
      expect(tester.takeException(), isNull);
      // ignore: avoid_print
      print('Git tags: 200 logical rows, $initial initially mounted');
    },
  );

  testWidgets('tag worktree uses reviewed commit and editable branch name', (
    tester,
  ) async {
    final client = _Client();
    client.tags.single['commitOid'] = _target;
    await _mount(
      tester,
      client,
      screen: const WorkspaceGitRefsScreen(hostId: 'host', workspaceId: 'ws'),
    );
    await _tap(tester, find.byTooltip('Actions for tag v1'));
    await _tap(tester, find.text('Open in new worktree'));
    expect(find.text('Target: Tag: v1'), findsOneWidget);
    expect(
      tester
          .widget<TextField>(find.widgetWithText(TextField, 'Branch name'))
          .controller
          ?.text,
      'v1',
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'Branch name'),
      'release/v1-worktree',
    );
    await tester.pumpAndSettle();
    await _tap(tester, _filled('Create worktree'));
    expect(find.textContaining('Tag: v1'), findsWidgets);
    await _tap(tester, find.text('Cancel'));
    expect(client.requests, isEmpty);
    await _tap(tester, _filled('Create worktree'));
    await _tap(tester, _filled('Create worktree').last);
    expect(client.requests.single, {
      'action': 'createWorktree',
      'projectId': 'p',
      'branch': 'release/v1-worktree',
      'targetOid': _target,
    });
    expect(find.text('Open worktree'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('tag worktree blocks retagging during confirmation', (
    tester,
  ) async {
    final client = _Client();
    await _mount(
      tester,
      client,
      screen: const WorkspaceGitRefsScreen(hostId: 'host', workspaceId: 'ws'),
    );
    await _tap(tester, find.byTooltip('Actions for tag v1'));
    await _tap(tester, find.text('Open in new worktree'));
    await _tap(tester, _filled('Create worktree'));
    // Even a new annotated object at the same commit invalidates the review.
    client.tags.single['objectOid'] = '9' * 40;
    await _tap(tester, _filled('Create worktree').last);
    expect(client.requests, isEmpty);
    expect(
      find.text('Tag or workspace changed. Go back and select the tag again.'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'tag worktree blocks a replacement workspace during confirmation',
    (tester) async {
      final client = _Client();
      await _mount(
        tester,
        client,
        screen: const WorkspaceGitRefsScreen(hostId: 'host', workspaceId: 'ws'),
      );
      await _tap(tester, find.byTooltip('Actions for tag v1'));
      await _tap(tester, find.text('Open in new worktree'));
      await _tap(tester, _filled('Create worktree'));
      client.wire = {...client.wire, 'instanceId': 'replacement'};
      await _tap(tester, _filled('Create worktree').last);
      expect(client.requests, isEmpty);
      expect(
        find.text(
          'Tag or workspace changed. Go back and select the tag again.',
        ),
        findsOneWidget,
      );
    },
  );

  testWidgets('non-commit tags cannot open a worktree', (tester) async {
    final client = _Client();
    client.tags.single['commitOid'] = null;
    await _mount(
      tester,
      client,
      screen: const WorkspaceGitRefsScreen(hostId: 'host', workspaceId: 'ws'),
    );
    await _tap(tester, find.byTooltip('Actions for tag v1'));
    expect(find.text('Open in new worktree'), findsNothing);
    expect(client.requests, isEmpty);
  });

  testWidgets('remote tag selection and fetch or push exact annotated tag', (
    tester,
  ) async {
    final client = _Client()..remotes = ['origin', 'backup'];
    await _mount(
      tester,
      client,
      screen: const WorkspaceGitRefsScreen(hostId: 'host', workspaceId: 'ws'),
    );
    await _tap(tester, find.byType(DropdownButton<String>));
    await _tap(tester, find.text('backup').last);
    await _tap(tester, find.byTooltip('Actions for tag v1'));
    await _tap(tester, find.text('Push tag to backup'));
    expect(client.requests, isEmpty);
    await _tap(tester, _filled('Push tag'));
    expect(client.requests.single['remote'], 'backup');
    expect(client.requests.single['objectOid'], 'f' * 40);
    expect(find.text('Pushed v1 to backup.'), findsOneWidget);
    await _tap(tester, find.widgetWithText(OutlinedButton, 'Fetch tags'));
    await _tap(tester, _filled('Fetch tags'));
    expect(client.requests.last['action'], 'fetchTags');
    expect(client.requests.last['remote'], 'backup');
    expect(find.text('downloaded'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
