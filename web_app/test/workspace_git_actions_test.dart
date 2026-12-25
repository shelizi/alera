import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/workspace_git_actions.dart';
import 'package:flutter_test/flutter_test.dart';

final _oid = 'a' * 40;

class _FakeClient extends Fake implements MobileRuntimeClient {
  List<String> staged = ['a', 'b'];
  final committed = <String>[];
  final batches = <int>[];

  @override
  bool get supportsWorkspaceGitBatch => true;

  @override
  Future<void> stageWorkspaceFiles({
    required String workspaceId,
    required List<String> relativePaths,
    required bool stage,
  }) async => batches.add(relativePaths.length);

  @override
  Future<MobileGitCommitPreview> loadWorkspaceGitCommitPreview(
    String workspaceId,
  ) async => .new(
    workspaceId: workspaceId,
    branch: 'main',
    headOid: _oid,
    indexTreeOid: _oid,
    stagedFiles: staged.length,
    paths: staged,
  );

  @override
  Future<String> commitWorkspaceGitStaged(
    MobileGitCommitPreview preview,
    String message,
  ) async {
    committed.add(message);
    return _oid;
  }
}

MobileGitSyncState _state({
  String? branch = 'topic',
  MobileGitSyncTarget? upstream,
  List<String> remotes = const [],
}) => .new(
  workspaceId: 'workspace',
  branch: branch,
  headOid: _oid,
  upstream: upstream,
  ahead: 0,
  behind: 0,
  clean: true,
  operationInProgress: false,
  remotes: remotes,
  remoteBranches: const [],
  remoteBranchesTruncated: false,
);

void main() {
  test('a commit holds exactly the files that were shown', () async {
    final client = _FakeClient();
    final git = WorkspaceGitActions(client: client, workspaceId: 'workspace');
    await git.commit('first', shown: {'a', 'b'});
    client.staged = ['a', 'b', 'c'];
    await expectLater(
      git.commit('second', shown: {'a', 'b'}),
      throwsStateError,
    );
    client.staged = ['a', 'c'];
    await expectLater(git.commit('third', shown: {'a', 'b'}), throwsStateError);
    expect(client.committed, ['first']);
  });

  test('many files are staged in requests the Host accepts', () async {
    final client = _FakeClient();
    await WorkspaceGitActions(
      client: client,
      workspaceId: 'workspace',
    ).stage([for (var i = 0; i < 450; i++) '$i'], stage: true);
    expect(client.batches, [200, 200, 50]);
  });

  test('a branch is pushed to its upstream or published by name', () {
    const upstream = MobileGitSyncTarget(remote: 'fork', branch: 'other');
    expect(
      syncTarget(_state(upstream: upstream, remotes: ['origin', 'fork']))
          ?.label,
      'fork/other',
    );
    expect(
      syncTarget(_state(remotes: ['fork', 'origin']))?.label,
      'origin/topic',
    );
    expect(syncTarget(_state()), isNull);
    expect(syncTarget(_state(branch: null, remotes: ['origin'])), isNull);
  });
}
