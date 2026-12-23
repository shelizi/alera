import 'package:alera/src/features/shell/application/branch_create_local_service.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_git_backend.dart';

void main() {
  late FakeGitBackend git;
  late BranchCreateLocalService service;

  setUp(() {
    git = FakeGitBackend()
      ..sourceBranches = <String>['main']
      ..headBranch = 'main'
      ..currentBranchesByPath['/repo'] = 'main'
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        headMessage: 'initial',
      );
    service = BranchCreateLocalService(git);
  });

  test('creates at HEAD and switches through callback by default', () async {
    final switched = <String>[];
    final result = await service.create(
      path: '/repo',
      expectedCurrentBranch: 'main',
      branchName: '  feat/from-status  ',
      switchAfterCreate: true,
      switchToBranch: (branch) async {
        switched.add(branch);
        git.currentBranchesByPath['/repo'] = branch;
      },
    );

    expect(result.branch, 'feat/from-status');
    expect(result.switched, isTrue);
    expect(result.switchError, isNull);
    expect(switched, <String>['feat/from-status']);
    expect(
      git.calls
          .where((call) => call.method == 'createBranchAtCommit')
          .single
          .args,
      <String, Object?>{
        'path': '/repo',
        'commitId': 'HEAD',
        'branch': 'feat/from-status',
        'checkout': false,
      },
    );
  });

  test(
    'allows creating without switching when working tree is dirty',
    () async {
      git.gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'pending.dart',
            area: GitChangeArea.unstaged,
            status: GitChangeStatus.modified,
          ),
        ],
      );
      var switchCalls = 0;

      final result = await service.create(
        path: '/repo',
        expectedCurrentBranch: 'main',
        branchName: 'without-switch',
        switchAfterCreate: false,
        switchToBranch: (_) async => switchCalls += 1,
      );

      expect(result.branch, 'without-switch');
      expect(result.switched, isFalse);
      expect(result.switchError, isNull);
      expect(switchCalls, 0);
      expect(
        git.calls.where((call) => call.method == 'createBranchAtCommit'),
        hasLength(1),
      );
    },
  );

  test('refuses dirty working tree when switching without creating', () async {
    git.gitStatusResult = const GitStatusResult(
      entries: <GitChangeEntry>[
        GitChangeEntry(
          path: 'untracked.dart',
          area: GitChangeArea.untracked,
          status: GitChangeStatus.untracked,
        ),
      ],
    );

    await expectLater(
      service.create(
        path: '/repo',
        expectedCurrentBranch: 'main',
        branchName: 'blocked',
        switchAfterCreate: true,
        switchToBranch: (_) async {},
      ),
      throwsA(
        isA<BranchCreateLocalException>().having(
          (error) => error.message,
          'message',
          contains('Switch After Creating'),
        ),
      ),
    );
    expect(
      git.calls.where((call) => call.method == 'createBranchAtCommit'),
      isEmpty,
    );
  });

  test('refuses invalid, empty, existing, or stale branch requests', () async {
    git.invalidBranchNames.add('bad..name');

    await expectLater(
      service.create(
        path: '/repo',
        expectedCurrentBranch: 'main',
        branchName: '   ',
        switchAfterCreate: true,
      ),
      throwsA(isA<BranchCreateLocalException>()),
    );
    await expectLater(
      service.create(
        path: '/repo',
        expectedCurrentBranch: 'main',
        branchName: 'bad..name',
        switchAfterCreate: true,
      ),
      throwsA(isA<BranchCreateLocalException>()),
    );
    await expectLater(
      service.create(
        path: '/repo',
        expectedCurrentBranch: 'main',
        branchName: 'main',
        switchAfterCreate: true,
      ),
      throwsA(isA<BranchCreateLocalException>()),
    );
    await expectLater(
      service.create(
        path: '/repo',
        expectedCurrentBranch: 'stale',
        branchName: 'never-created',
        switchAfterCreate: true,
      ),
      throwsA(isA<BranchCreateLocalException>()),
    );
    expect(
      git.calls.where((call) => call.method == 'createBranchAtCommit'),
      isEmpty,
    );
  });

  test(
    'refuses unborn repository and active merge or conflict state',
    () async {
      git.gitRepositoryStateResult = const GitRepositoryState(branch: 'main');
      await expectLater(
        service.create(
          path: '/repo',
          expectedCurrentBranch: 'main',
          branchName: 'first',
          switchAfterCreate: false,
        ),
        throwsA(
          isA<BranchCreateLocalException>().having(
            (error) => error.message,
            'message',
            'A branch requires an existing commit.',
          ),
        ),
      );

      git.gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        headMessage: 'initial',
        hasConflicts: true,
      );
      await expectLater(
        service.create(
          path: '/repo',
          expectedCurrentBranch: 'main',
          branchName: 'conflicted',
          switchAfterCreate: false,
        ),
        throwsA(
          isA<BranchCreateLocalException>().having(
            (error) => error.message,
            'message',
            'Finish the current Git operation before creating a branch.',
          ),
        ),
      );
      git.gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        headMessage: 'initial',
        mergeInProgress: true,
      );
      await expectLater(
        service.create(
          path: '/repo',
          expectedCurrentBranch: 'main',
          branchName: 'merging',
          switchAfterCreate: false,
        ),
        throwsA(isA<BranchCreateLocalException>()),
      );
      expect(
        git.calls.where((call) => call.method == 'createBranchAtCommit'),
        isEmpty,
      );
    },
  );

  test('reports partial outcome when switch fails after creation', () async {
    final result = await service.create(
      path: '/repo',
      expectedCurrentBranch: 'main',
      branchName: 'feat/created',
      switchAfterCreate: true,
      switchToBranch: (_) async => throw StateError('checkout blocked'),
    );

    expect(result.branch, 'feat/created');
    expect(result.switched, isFalse);
    expect(result.switchError, contains('checkout blocked'));
    expect(
      git.calls.where((call) => call.method == 'createBranchAtCommit'),
      hasLength(1),
    );
  });

  test(
    'reports partial outcome when HEAD changes right after creation',
    () async {
      var currentReads = 0;
      final switchingGit =
          _MutableCurrentBranchFakeGitBackend(
              onCurrentBranch: () {
                currentReads += 1;
                return currentReads >= 3 ? 'other' : 'main';
              },
            )
            ..sourceBranches = <String>['main']
            ..gitRepositoryStateResult = const GitRepositoryState(
              branch: 'main',
              headMessage: 'initial',
            );
      var switchCalls = 0;

      final result = await BranchCreateLocalService(switchingGit).create(
        path: '/repo',
        expectedCurrentBranch: 'main',
        branchName: 'feat/raced',
        switchAfterCreate: true,
        switchToBranch: (_) async => switchCalls += 1,
      );

      expect(result.branch, 'feat/raced');
      expect(result.switched, isFalse);
      expect(result.switchError, 'Current branch changed after creation.');
      expect(switchCalls, 0);
    },
  );

  test('operates on the provided nested repository path', () async {
    git.currentBranchesByPath['/repo/nested'] = 'main';

    final result = await service.create(
      path: '/repo/nested',
      expectedCurrentBranch: 'main',
      branchName: 'feat/nested',
      switchAfterCreate: false,
    );

    expect(result.branch, 'feat/nested');
    expect(
      git.calls
          .where((call) => call.method == 'createBranchAtCommit')
          .single
          .args,
      <String, Object?>{
        'path': '/repo/nested',
        'commitId': 'HEAD',
        'branch': 'feat/nested',
        'checkout': false,
      },
    );
  });

  test(
    'refuses unsaved editor buffers when switching without creating',
    () async {
      await expectLater(
        service.create(
          path: '/repo',
          expectedCurrentBranch: 'main',
          branchName: 'blocked-by-editor',
          switchAfterCreate: true,
          hasUnsavedEditorChanges: () => true,
          switchToBranch: (_) async {},
        ),
        throwsA(
          isA<BranchCreateLocalException>().having(
            (error) => error.message,
            'message',
            'Save unsaved editor buffers before changing Git',
          ),
        ),
      );
      expect(
        git.calls.where((call) => call.method == 'createBranchAtCommit'),
        isEmpty,
      );
    },
  );

  test(
    'allows unsaved editor buffers when switchAfterCreate is false',
    () async {
      final result = await service.create(
        path: '/repo',
        expectedCurrentBranch: 'main',
        branchName: 'allowed-with-dirty-editor',
        switchAfterCreate: false,
        hasUnsavedEditorChanges: () => true,
      );

      expect(result.branch, 'allowed-with-dirty-editor');
      expect(result.switched, isFalse);
      expect(result.switchError, isNull);
    },
  );

  test(
    'reports partial outcome when editor becomes dirty right after creation',
    () async {
      var reads = 0;
      var switchCalls = 0;
      final result = await service.create(
        path: '/repo',
        expectedCurrentBranch: 'main',
        branchName: 'feat/late-dirty-editor',
        switchAfterCreate: true,
        hasUnsavedEditorChanges: () {
          reads += 1;
          return reads >= 2;
        },
        switchToBranch: (_) async => switchCalls += 1,
      );

      expect(result.branch, 'feat/late-dirty-editor');
      expect(result.switched, isFalse);
      expect(
        result.switchError,
        'Save unsaved editor buffers before changing Git',
      );
      expect(switchCalls, 0);
    },
  );
}

class _MutableCurrentBranchFakeGitBackend extends FakeGitBackend {
  _MutableCurrentBranchFakeGitBackend({required this.onCurrentBranch});

  final String Function() onCurrentBranch;

  @override
  Future<String> currentBranch(String path) async {
    calls.add(GitBackendCall('currentBranch', <String, Object?>{'path': path}));
    return onCurrentBranch();
  }
}
