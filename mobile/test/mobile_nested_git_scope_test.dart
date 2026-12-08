import 'dart:async';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_scope_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, Object?> scopeJson({String root = 'packages/inner'}) => {
  'workspaceId': 'ws',
  'gitRoot': root,
  'branch': 'main',
  'detachedHead': false,
  'checkoutSupported': false,
  'truncated': false,
  'items': [
    {
      'relativePath': 'note.txt',
      'status': 'modified',
      'staged': true,
      'unstaged': true,
      'untracked': false,
    },
    {
      'relativePath': 'new.txt',
      'status': 'added',
      'staged': false,
      'unstaged': true,
      'untracked': true,
    },
  ],
};
Map<String, Object?> patchJson({
  String root = 'packages/inner',
  String area = 'staged',
}) => {
  'workspaceId': 'ws',
  'gitRoot': root,
  'relativePath': 'note.txt',
  'area': area,
  'fullContext': false,
  'truncated': false,
  'patch': '@@ -1 +1 @@\n-old\n+inner\n',
};

class _Client implements MobileRuntimeClient {
  final statuses = <String>[];
  final patches = <(String, String, MobileGitDiffArea)>[];
  bool includeBranches = false;
  Completer<MobileWorkspaceFileDiff>? pending;
  @override
  bool get supportsNestedGitScope => true;
  @override
  bool get supportsNestedGitWrites => false;
  @override
  bool get supportsNestedGitBranchWrites => false;
  @override
  Future<MobileNestedGitScope> loadNestedGitScope(
    String workspaceId,
    String gitRoot,
  ) async {
    expect(workspaceId, 'ws');
    statuses.add(gitRoot);
    return MobileNestedGitScope.parse(
      scopeJson(root: gitRoot)
        ..addAll(includeBranches ? {'localBranches': _branchJson()} : {}),
      workspaceId,
      gitRoot,
    );
  }

  @override
  Future<MobileWorkspaceFileDiff> loadNestedGitPatch(
    MobileNestedGitScope scope,
    String path,
    MobileGitDiffArea area,
  ) async {
    patches.add((scope.gitRoot, path, area));
    if (pending != null) return pending!.future;
    return parseNestedGitPatch(
      patchJson(root: scope.gitRoot, area: area.name),
      scope,
      path,
      area,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

final _token = 'a' * 64;
final _head = 'b' * 40;
final _tree = 'c' * 40;
final _commit = 'd' * 40;

Map<String, Object?> _branchJson() => {
  'branch': 'main',
  'headOid': _head,
  'truncated': false,
  'items': [
    {'name': 'topic/feature', 'oid': _commit, 'current': false},
    {'name': 'main', 'oid': _head, 'current': true},
  ],
};

Map<String, Object?> _stageJson(
  MobileNestedGitScope scope,
  List<String> paths,
  bool stage, {
  bool applied = false,
}) => {
  'workspaceId': scope.workspaceId,
  'gitRoot': scope.gitRoot,
  'relativePaths': paths,
  'stage': stage,
  'branch': scope.branch,
  'headOid': _head,
  'reviewToken': _token,
  'applied': applied,
};
Map<String, Object?> _previewJson(MobileNestedGitScope scope) => {
  'workspaceId': scope.workspaceId,
  'gitRoot': scope.gitRoot,
  'branch': scope.branch,
  'headOid': _head,
  'indexTreeOid': _tree,
  'paths': ['note.txt'],
  'stagedFiles': 1,
  'reviewToken': _token,
};
Map<String, Object?> _receiptJson(MobileNestedGitCommitPreview preview) => {
  'workspaceId': preview.scope.workspaceId,
  'gitRoot': preview.scope.gitRoot,
  'branch': preview.branch,
  'parentOid': preview.headOid,
  'indexTreeOid': preview.indexTreeOid,
  'commitOid': _commit,
  'reviewToken': preview.reviewToken,
  'applied': true,
};

class _WriteClient extends _Client {
  final stageReviews = <(String, List<String>, bool)>[];
  final staged = <(String, List<String>, bool)>[];
  final previews = <String>[];
  final commitPatches = <String>[];
  final commits = <(String, String)>[];
  bool failStage = false;
  Completer<MobileNestedGitStageReview>? pendingReview;
  @override
  bool get supportsNestedGitWrites => true;
  @override
  Future<MobileNestedGitStageReview> reviewNestedGitStage(
    MobileNestedGitScope scope,
    List<String> paths,
    bool stage,
  ) async {
    stageReviews.add((scope.gitRoot, paths, stage));
    if (pendingReview != null) return pendingReview!.future;
    return MobileNestedGitStageReview.parse(
      _stageJson(scope, paths, stage),
      scope,
      paths,
      stage,
    );
  }

  @override
  Future<void> applyNestedGitStage(MobileNestedGitStageReview review) async {
    staged.add((review.scope.gitRoot, review.paths, review.stage));
    if (failStage) throw StateError('unconfirmed');
    review.verifyApplied(
      _stageJson(review.scope, review.paths, review.stage, applied: true),
    );
  }

  @override
  Future<MobileNestedGitCommitPreview> loadNestedGitCommitPreview(
    MobileNestedGitScope scope,
  ) async {
    previews.add(scope.gitRoot);
    return MobileNestedGitCommitPreview.parse(_previewJson(scope), scope);
  }

  @override
  Future<MobileWorkspaceFileDiff> loadNestedGitCommitPatch(
    MobileNestedGitCommitPreview preview,
    String path,
  ) async {
    commitPatches.add(path);
    return preview.parsePatch(
      patchJson(root: preview.scope.gitRoot)
        ..['reviewToken'] = preview.reviewToken,
      path,
    );
  }

  @override
  Future<String> commitNestedGit(
    MobileNestedGitCommitPreview preview,
    String message,
  ) async {
    commits.add((preview.scope.gitRoot, message));
    return preview.verifyCommit(_receiptJson(preview));
  }
}

class _BranchClient extends _WriteClient {
  final refs = <String, String>{'main': _head, 'topic/feature': _commit};
  final applied = <MobileNestedGitBranchReview>[];
  String active = 'main';
  bool dirty = false;
  bool failApply = false;

  @override
  bool get supportsNestedGitBranchWrites => true;

  @override
  Future<MobileNestedGitScope> loadNestedGitScope(
    String workspaceId,
    String gitRoot,
  ) async {
    statuses.add(gitRoot);
    final raw = scopeJson(root: gitRoot);
    raw['branch'] = active;
    if (!dirty) raw['items'] = [];
    raw['localBranches'] = {
      'branch': active,
      'headOid': refs[active],
      'truncated': false,
      'items': [
        for (final entry in refs.entries)
          {
            'name': entry.key,
            'oid': entry.value,
            'current': entry.key == active,
          },
      ],
    };
    return MobileNestedGitScope.parse(raw, workspaceId, gitRoot);
  }

  @override
  Future<MobileNestedGitBranchReview> reviewNestedGitBranch(
    MobileNestedGitScope scope,
    MobileNestedGitBranch source,
    MobileNestedGitBranchAction action,
    String? destination,
  ) async {
    return MobileNestedGitBranchReview.parse(
      {
        ...MobileNestedGitBranchReview.buildRequest(
          scope,
          source,
          action,
          destination,
        ),
        'reviewToken': _token,
        'applied': false,
        'resultBranch': active,
        'resultHeadOid': refs[active],
      },
      scope,
      source,
      action,
      destination,
    );
  }

  @override
  Future<void> applyNestedGitBranch(MobileNestedGitBranchReview review) async {
    applied.add(review);
    if (failApply) throw StateError('unconfirmed');
    switch (review.action) {
      case MobileNestedGitBranchAction.create:
        refs[review.destination!] = review.source.oid;
      case MobileNestedGitBranchAction.rename:
        refs.remove(review.source.name);
        refs[review.destination!] = review.source.oid;
      case MobileNestedGitBranchAction.delete:
        refs.remove(review.source.name);
      case MobileNestedGitBranchAction.checkout:
        active = review.source.name;
    }
    review.verifyApplied({
      ...review.request,
      'reviewToken': review.reviewToken,
      'applied': true,
      'resultBranch': active,
      'resultHeadOid': refs[active],
    });
  }
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

Future<void> _mount(
  WidgetTester tester,
  _Client client,
  bool Function() current,
) async {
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
        home: WorkspaceNestedGitScopeScreen(
          hostId: 'host',
          workspaceId: 'ws',
          workspaceName: 'Workspace',
          gitRoot: 'packages/inner',
          client: client,
          isCurrent: current,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  test('branch review and receipt reject foreign scope, stale OID and protected selection', () {
    final scope = MobileNestedGitScope.parse(
      scopeJson()..['localBranches'] = _branchJson(),
      'ws',
      'packages/inner',
    );
    final source = scope.localBranches!.items.singleWhere(
      (item) => !item.current,
    );
    final current = scope.localBranches!.items.singleWhere(
      (item) => item.current,
    );
    expect(
      validNestedBranchAction(
        scope,
        current,
        MobileNestedGitBranchAction.delete,
        null,
      ),
      isFalse,
    );
    expect(
      validNestedBranchAction(
        scope,
        source,
        MobileNestedGitBranchAction.checkout,
        null,
      ),
      isFalse,
    );
    expect(
      validNestedBranchAction(
        scope,
        source,
        MobileNestedGitBranchAction.create,
        'main',
      ),
      isFalse,
    );
    final request = MobileNestedGitBranchReview.buildRequest(
      scope,
      source,
      MobileNestedGitBranchAction.rename,
      'topic/renamed',
    );
    final raw = <String, Object?>{
      ...request,
      'reviewToken': _token,
      'applied': false,
      'resultBranch': 'main',
      'resultHeadOid': _head,
    };
    final review = MobileNestedGitBranchReview.parse(
      raw,
      scope,
      source,
      MobileNestedGitBranchAction.rename,
      'topic/renamed',
    );
    for (final bad in [
      {...raw, 'gitRoot': 'outer'},
      {...raw, 'sourceOid': _head},
      {...raw, 'newBranch': 'unexpected'},
      {...raw, 'resultBranch': 'other'},
    ]) {
      expect(
        () => MobileNestedGitBranchReview.parse(
          bad,
          scope,
          source,
          MobileNestedGitBranchAction.rename,
          'topic/renamed',
        ),
        throwsFormatException,
      );
    }
    review.verifyApplied({...raw, 'applied': true});
    expect(
      () => review.verifyApplied({
        ...raw,
        'applied': true,
        'reviewToken': 'e' * 64,
      }),
      throwsFormatException,
    );
  });

  testWidgets(
    'nested branch actions confirm and refresh exact local repository',
    (tester) async {
      final client = _BranchClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-branches')));
      await tester.pumpAndSettle();
      Future<void> select(String branch, String action) async {
        final menu = find.byKey(ValueKey('nested-branch-actions-$branch'));
        await tester.ensureVisible(menu);
        await tester.tap(menu);
        await tester.pumpAndSettle();
        await tester.tap(find.text(action));
        await tester.pumpAndSettle();
      }

      Future<void> name(String value) async {
        await tester.enterText(
          find.byKey(const ValueKey('nested-branch-name')),
          value,
        );
        await tester.tap(find.text('Review'));
        await tester.pumpAndSettle();
      }

      Future<void> confirm() async {
        await tester.tap(find.byKey(const ValueKey('nested-branch-confirm')));
        await tester.pumpAndSettle();
      }

      await select('main', 'Create branch');
      await name('topic/new');
      expect(find.text('Create branch?'), findsOneWidget);
      expect(client.applied, isEmpty);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(client.applied, isEmpty);
      await select('main', 'Create branch');
      await name('topic/new');
      await confirm();
      expect(client.refs['topic/new'], _head);
      expect(
        find.byKey(const ValueKey('nested-branch-topic/new')),
        findsOneWidget,
      );
      await select('topic/new', 'Rename branch');
      await name('topic/renamed');
      await confirm();
      expect(client.refs.containsKey('topic/new'), isFalse);
      expect(client.refs['topic/renamed'], _head);
      await select('topic/renamed', 'Delete merged branch');
      await confirm();
      expect(client.refs.containsKey('topic/renamed'), isFalse);
      await select('topic/feature', 'Switch branch');
      await confirm();
      expect(client.active, 'topic/feature');
      expect(client.applied.map((review) => review.action).toList(), [
        MobileNestedGitBranchAction.create,
        MobileNestedGitBranchAction.rename,
        MobileNestedGitBranchAction.delete,
        MobileNestedGitBranchAction.checkout,
      ]);
      expect(
        client.applied.every(
          (review) => review.scope.gitRoot == 'packages/inner',
        ),
        isTrue,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Host replacement while branch confirmation is open prevents apply',
    (tester) async {
      final client = _BranchClient();
      var current = true;
      await _mount(tester, client, () => current);
      await tester.tap(find.byKey(const ValueKey('nested-git-branches')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-branch-actions-topic/feature')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Switch branch'));
      await tester.pumpAndSettle();
      expect(find.text('Switch branch?'), findsOneWidget);
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      await tester.tap(find.byKey(const ValueKey('nested-branch-confirm')));
      await tester.pumpAndSettle();
      expect(client.applied, isEmpty);
      expect(
        find.text('Repository scope changed. Return to Source Control.'),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  test('nested branch catalog validates current identity and old Host compatibility', () {
    final old = MobileNestedGitScope.parse(scopeJson(), 'ws', 'packages/inner');
    expect(old.localBranches, isNull);
    final scope = MobileNestedGitScope.parse(
      scopeJson()..['localBranches'] = _branchJson(),
      'ws',
      'packages/inner',
    );
    expect(scope.localBranches!.items.length, 2);
    expect(
      scope.localBranches!.items.where((item) => item.current).single.name,
      'main',
    );
    for (final invalid in [
      _branchJson()..['branch'] = 'outer',
      _branchJson()..['headOid'] = _commit,
      _branchJson()
        ..['items'] = [
          {'name': 'main', 'oid': _head, 'current': true},
          {'name': 'main', 'oid': _head, 'current': true},
        ],
      _branchJson()
        ..['items'] = [
          {'name': 'topic/feature', 'oid': _commit, 'current': true},
        ],
    ]) {
      expect(
        () => MobileNestedGitScope.parse(
          scopeJson()..['localBranches'] = invalid,
          'ws',
          'packages/inner',
        ),
        throwsFormatException,
      );
    }
  });

  testWidgets(
    'nested local branch list filters and retires when Host changes',
    (tester) async {
      final client = _Client()..includeBranches = true;
      var current = true;
      await _mount(tester, client, () => current);
      await tester.tap(find.byKey(const ValueKey('nested-git-branches')));
      await tester.pumpAndSettle();
      expect(find.text('Local branches · Read-only'), findsOneWidget);
      expect(find.byKey(const ValueKey('nested-branch-main')), findsOneWidget);
      expect(
        find.byKey(const ValueKey('nested-branch-topic/feature')),
        findsOneWidget,
      );
      expect(find.textContaining('Current · '), findsOneWidget);
      await tester.enterText(
        find.byKey(const ValueKey('nested-branch-search')),
        'feature',
      );
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('nested-branch-main')), findsNothing);
      expect(
        find.byKey(const ValueKey('nested-branch-topic/feature')),
        findsOneWidget,
      );
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      await tester.pumpAndSettle();
      expect(
        find.text('Repository scope changed. Return to Source Control.'),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('nested-branch-topic/feature')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  test('nested status and patches require exact root and change area', () {
    final scope = MobileNestedGitScope.parse(
      scopeJson(),
      'ws',
      'packages/inner',
    );
    expect(
      scope.changes(MobileGitDiffArea.staged).single.relativePath,
      'note.txt',
    );
    expect(
      scope.changes(MobileGitDiffArea.unstaged).single.relativePath,
      'note.txt',
    );
    expect(
      scope.changes(MobileGitDiffArea.untracked).single.relativePath,
      'new.txt',
    );
    expect(
      parseNestedGitPatch(
        patchJson(),
        scope,
        'note.txt',
        MobileGitDiffArea.staged,
      ).patch,
      contains('+inner'),
    );
    for (final change in <Map<String, Object?>>[
      {'workspaceId': 'other'},
      {'gitRoot': 'outer'},
      {'checkoutSupported': true},
      {'truncated': null},
      {
        'items': [
          {
            'relativePath': '../outside',
            'status': 'modified',
            'staged': true,
            'unstaged': false,
            'untracked': false,
          },
        ],
      },
    ]) {
      expect(
        () => MobileNestedGitScope.parse(
          scopeJson()..addAll(change),
          'ws',
          'packages/inner',
        ),
        throwsFormatException,
      );
    }
    for (final change in <Map<String, Object?>>[
      {'workspaceId': 'other'},
      {'gitRoot': 'outer'},
      {'area': 'unstaged'},
      {'relativePath': 'other.txt'},
      {'fullContext': true},
    ]) {
      expect(
        () => parseNestedGitPatch(
          patchJson()..addAll(change),
          scope,
          'note.txt',
          MobileGitDiffArea.staged,
        ),
        throwsFormatException,
      );
    }
    expect(
      () => parseNestedGitPatch(
        patchJson(),
        scope,
        'note.txt',
        MobileGitDiffArea.untracked,
      ),
      throwsFormatException,
    );
    expect(validNestedGitPath('../outside'), isFalse);
    expect(validNestedGitPath('packages/.git'), isFalse);
  });
  testWidgets(
    '320dp nested source control groups exact changes and opens selected patch without root mutations',
    (tester) async {
      final client = _Client();
      await _mount(tester, client, () => true);
      expect(client.statuses, ['packages/inner']);
      expect(find.text('/packages/inner'), findsOneWidget);
      expect(find.text('Nested repository · Read-only'), findsOneWidget);
      expect(find.byKey(const ValueKey('nested-git-branches')), findsNothing);
      expect(find.text('Staged · 1'), findsOneWidget);
      expect(find.text('Unstaged · 1'), findsOneWidget);
      final staged = find.byKey(const ValueKey('nested-git-staged-note.txt'));
      await tester.ensureVisible(staged);
      await tester.tap(staged);
      await tester.pumpAndSettle();
      expect(client.patches, [
        ('packages/inner', 'note.txt', MobileGitDiffArea.staged),
      ]);
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      expect(find.text('/packages/inner · Staged'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('nested-git-workspace-root')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets('retired Host cannot display a late nested patch', (
    tester,
  ) async {
    final client = _Client()..pending = Completer<MobileWorkspaceFileDiff>();
    var current = true;
    await _mount(tester, client, () => current);
    await tester.tap(find.byKey(const ValueKey('nested-git-staged-note.txt')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    client.pending!.complete(
      parseNestedGitPatch(
        patchJson(),
        MobileNestedGitScope.parse(scopeJson(), 'ws', 'packages/inner'),
        'note.txt',
        MobileGitDiffArea.staged,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(MobileGitPatchView), findsNothing);
    expect(
      find.text('Repository scope changed. Return to Source Control.'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  test('reviewed nested Git writes bind exact selection, branch and immutable commit tree', () {
    final scope = MobileNestedGitScope.parse(
      scopeJson(),
      'ws',
      'packages/inner',
    );
    final review = MobileNestedGitStageReview.parse(
      _stageJson(scope, ['note.txt'], true),
      scope,
      ['note.txt'],
      true,
    );
    expect(review.paths, ['note.txt']);
    for (final change in <Map<String, Object?>>[
      {'gitRoot': 'outer'},
      {
        'relativePaths': ['new.txt'],
      },
      {'branch': 'other'},
      {'applied': true},
      {'reviewToken': 'bad'},
    ]) {
      expect(
        () => MobileNestedGitStageReview.parse(
          _stageJson(scope, ['note.txt'], true)..addAll(change),
          scope,
          ['note.txt'],
          true,
        ),
        throwsFormatException,
      );
    }
    expect(
      () => review.verifyApplied(
        _stageJson(scope, ['note.txt'], true, applied: true)
          ..['headOid'] = 'e' * 40,
      ),
      throwsFormatException,
    );
    review.verifyApplied(_stageJson(scope, ['note.txt'], true, applied: true));
    expect(
      validNestedGitStageSelection(scope, ['note.txt', 'note.txt'], true),
      isFalse,
    );
    expect(validNestedGitStageSelection(scope, ['new.txt'], false), isFalse);
    final preview = MobileNestedGitCommitPreview.parse(
      _previewJson(scope),
      scope,
    );
    expect(preview.paths, ['note.txt']);
    expect(preview.verifyCommit(_receiptJson(preview)), _commit);
    for (final change in <Map<String, Object?>>[
      {'gitRoot': 'outer'},
      {'parentOid': 'e' * 40},
      {'indexTreeOid': 'e' * 40},
      {'applied': false},
      {'reviewToken': 'e' * 64},
    ]) {
      expect(
        () => preview.verifyCommit(_receiptJson(preview)..addAll(change)),
        throwsFormatException,
      );
    }
    expect(
      () => MobileNestedGitCommitPreview.parse(
        _previewJson(scope)..['stagedFiles'] = 2,
        scope,
      ),
      throwsFormatException,
    );
  });

  testWidgets(
    'nested staging requires explicit review, refreshes success and blocks unknown results',
    (tester) async {
      final client = _WriteClient();
      await _mount(tester, client, () => true);
      final stage = find.byKey(
        const ValueKey('nested-stage-unstaged-note.txt'),
      );
      await tester.ensureVisible(stage);
      await tester.tap(stage);
      await tester.pumpAndSettle();
      expect(find.text('Stage selected files?'), findsOneWidget);
      expect(client.staged, isEmpty);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(client.staged, isEmpty);
      await tester.tap(stage);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Stage'));
      await tester.pumpAndSettle();
      expect(client.staged.single.$1, 'packages/inner');
      expect(client.staged.single.$2, ['note.txt']);
      expect(client.staged.single.$3, isTrue);
      expect(client.statuses.length, 2);
      client.failStage = true;
      final unstage = find.byKey(
        const ValueKey('nested-stage-staged-note.txt'),
      );
      await tester.ensureVisible(unstage);
      await tester.tap(unstage);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Unstage'));
      await tester.pumpAndSettle();
      expect(client.staged.length, 2);
      expect(find.textContaining('Staging result unconfirmed'), findsOneWidget);
      expect(tester.widget<IconButton>(unstage).onPressed, isNull);
      await tester.tap(find.byTooltip('Refresh nested repository'));
      await tester.pumpAndSettle();
      expect(tester.widget<IconButton>(unstage).onPressed, isNotNull);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'nested commit reviews staged path and confirmation without using outer root',
    (tester) async {
      final client = _WriteClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-commit')));
      await tester.pumpAndSettle();
      expect(client.previews, ['packages/inner']);
      final path = find.byKey(const ValueKey('nested-commit-path-note.txt'));
      await tester.ensureVisible(path);
      await tester.tap(path);
      await tester.pumpAndSettle();
      expect(client.commitPatches, ['note.txt']);
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      final message = find.byKey(const ValueKey('nested-commit-message'));
      await tester.ensureVisible(message);
      await tester.enterText(message, 'Nested review');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-commit-confirm')));
      await tester.pumpAndSettle();
      expect(client.commits, isEmpty);
      expect(find.text('Commit nested staged changes?'), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, 'Commit'));
      await tester.pumpAndSettle();
      expect(client.commits, [('packages/inner', 'Nested review')]);
      expect(find.text('Committed dddddddddddd'), findsOneWidget);
      await tester.tap(find.text('Done'));
      await tester.pumpAndSettle();
      expect(client.statuses.length, 2);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('Host replacement during stage review prevents confirmation', (
    tester,
  ) async {
    final client = _WriteClient()
      ..pendingReview = Completer<MobileNestedGitStageReview>();
    var current = true;
    await _mount(tester, client, () => current);
    final stage = find.byKey(const ValueKey('nested-stage-unstaged-note.txt'));
    await tester.ensureVisible(stage);
    await tester.tap(stage);
    await tester.pump();
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    final scope = MobileNestedGitScope.parse(
      scopeJson(),
      'ws',
      'packages/inner',
    );
    client.pendingReview!.complete(
      MobileNestedGitStageReview.parse(
        _stageJson(scope, ['note.txt'], true),
        scope,
        ['note.txt'],
        true,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Stage selected files?'), findsNothing);
    expect(client.staged, isEmpty);
    expect(find.textContaining('Host or folder changed'), findsOneWidget);
  });
}
