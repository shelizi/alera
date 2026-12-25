import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branch_actions.dart';
import 'package:flutter_test/flutter_test.dart';

final _oid = 'a' * 40;

MobileLocalBranch _branch(String name) =>
    .new(name: name, oid: _oid, protected: name == 'main', merged: true);

final _catalog = MobileLocalBranchCatalog(
  workspaceId: 'workspace',
  projectId: 'project',
  instanceId: 'instance',
  branch: 'main',
  headOid: _oid,
  operationInProgress: false,
  truncated: false,
  items: [_branch('main'), _branch('topic')],
);

class _FakeClient extends Fake implements MobileRuntimeClient {
  final calls = <String>[];
  bool refuse = false;

  @override
  Future<List<WorkspaceSummary>> listWorkspaces() async => [
    for (final id in ['other', 'workspace'])
      .fromJson({
        'id': id,
        'projectId': 'project',
        'name': id,
        'path': '/$id',
        'branch': 'main',
        'status': 'active',
      }),
  ];

  @override
  Future<WorkspaceSummary> switchWorkspaceBranch(
    WorkspaceSummary observed,
    String branch,
  ) async {
    if (branch == 'blocked') throw StateError('git checkout failed');
    calls.add('switch ${observed.id} $branch');
    return observed;
  }

  @override
  Future<MobileLocalBranchCatalog> mutateWorkspaceGitBranch(
    MobileLocalBranchCatalog observed,
    MobileLocalBranchAction action,
    MobileLocalBranch source, {
    String? newBranch,
  }) async {
    if (refuse) throw StateError('refused');
    calls.add('${action.name} ${source.name} $newBranch');
    return observed;
  }
}

void main() {
  test('a new branch is switched to only after it was created', () async {
    final client = _FakeClient();
    final actions = WorkspaceBranchActions(
      client: client,
      workspaceId: 'workspace',
    );
    await actions.create(_catalog, _catalog.items.first, 'new');
    expect(client.calls, ['create main new', 'switch workspace new']);
    client.refuse = true;
    await expectLater(
      actions.create(_catalog, _catalog.items.first, 'other'),
      throwsStateError,
    );
    expect(client.calls.length, 2);
  });

  test(
    'says what to do when Git refuses to switch',
    () => expectLater(
      WorkspaceBranchActions(
        client: _FakeClient(),
        workspaceId: 'workspace',
      ).switchTo('blocked'),
      throwsA(
        isA<StateError>().having(
          (error) => error.message,
          'message',
          contains('commit or discard'),
        ),
      ),
    ),
  );

  test('explains why a branch name cannot be used', () {
    expect(invalidBranchName(_catalog, 'feat/new'), isNull);
    expect(invalidBranchName(_catalog, 'topic'), contains('already exists'));
    expect(invalidBranchName(_catalog, 'a b'), contains('cannot be used'));
  });
}
