import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/workspace_file_actions.dart';
import 'package:alera_web/src/features/workbench/application/workspace_merge.dart';
import 'package:alera_web/src/features/workbench/application/workspace_stashes.dart';
import 'package:flutter_test/flutter_test.dart';

final _oid = 'a' * 40;

class _State extends Fake implements MobileGitIntegrationState {
  _State(this.snapshot, [this.outcome]);
  @override
  final MobileGitIntegrationSnapshot snapshot;
  @override
  final String? outcome;
}

class _Snapshot extends Fake implements MobileGitIntegrationSnapshot {
  _Snapshot({this.clean = true, this.canFinish = false});
  @override
  final bool clean;
  @override
  bool get merging => !clean;
  @override
  final bool canFinish;
}

class _File(@override final String name, @override final int size)
    implements LocalFile {
  @override
  Stream<List<int>> read() => const .empty();
}

class _FakeClient extends Fake implements MobileRuntimeClient {
  _Snapshot snapshot = _Snapshot();
  String outcome = 'completed';
  bool dropConfirmed = true;
  final sent = <(MobileGitIntegrationAction, Map<String, Object?>)>[];
  final uploads = <String>[];

  @override
  Future<MobileGitIntegrationState> loadWorkspaceGitIntegration(
    String workspaceId, {
    String? relativePath,
  }) async => _State(snapshot);

  @override
  Future<MobileGitIntegrationState> integrateWorkspaceGit(
    MobileGitIntegrationState observed,
    MobileGitIntegrationAction action,
    Map<String, Object?> extra,
  ) async {
    sent.add((action, extra));
    return _State(snapshot, outcome);
  }

  @override
  Future<MobileGitStashPopResult> popWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  ) async => .new(state: observed, dropConfirmed: dropConfirmed);

  @override
  Future<MobileWorkspaceUploadReview> reviewWorkspaceUpload({
    required String workspaceId,
    required String relativeDirectory,
    required String name,
    required int sizeBytes,
  }) async {
    uploads.add('$relativeDirectory/$name');
    throw StateError('stop');
  }
}

void main() {
  final branch = MobileLocalBranch(
    name: 'topic',
    oid: _oid,
    protected: false,
    merged: false,
  );
  late _FakeClient client;
  late WorkspaceMerge merge;
  setUp(() {
    client = _FakeClient();
    merge = .new(client: client, workspaceId: 'w');
  });

  test('a merge names the commit the user was shown', () async {
    expect(await merge.merge(branch), isNull);
    final (action, extra) = client.sent.single;
    expect(action, MobileGitIntegrationAction.merge);
    expect(extra.values, contains(_oid));
  });

  test('a workspace with changes is not merged or rebased', () async {
    client.snapshot = _Snapshot(clean: false);
    await expectLater(merge.merge(branch), throwsStateError);
    await expectLater(merge.rebaseOnto(branch), throwsStateError);
    expect(client.sent, isEmpty);
  });

  test('conflicts are explained and an unknown result is an error', () async {
    client.outcome = 'conflict';
    expect(await merge.merge(branch), contains('conflicts'));
    client.outcome = 'aborted';
    expect(await merge.rebaseOnto(branch), contains('nothing was changed'));
    client.outcome = 'unconfirmed';
    await expectLater(merge.merge(branch), throwsStateError);
  });

  test('a merge with conflicts cannot be finished', () async {
    await expectLater(merge.finish(), throwsStateError);
    client.snapshot = _Snapshot(clean: false, canFinish: true);
    await merge.finish();
    expect(client.sent.single.$1, MobileGitIntegrationAction.finishMerge);
  });

  test('a stash that stays behind is reported', () async {
    final stashes = WorkspaceStashes(client: client, workspaceId: 'w');
    final state = MobileGitStashState(
      workspaceId: 'w',
      branch: 'main',
      headOid: _oid,
      trackedChanges: false,
      operationInProgress: false,
      items: const [],
      truncated: false,
    );
    final item = MobileGitStashItem(oid: _oid, message: 'WIP');
    await stashes.pop(state, item);
    client.dropConfirmed = false;
    await expectLater(stashes.pop(state, item), throwsStateError);
  });

  test('nothing is uploaded when one of the files is refused', () async {
    final files = WorkspaceFileActions(client: client, workspaceId: 'w');
    Future<void> upload(List<LocalFile> chosen) =>
        files.upload('docs', chosen, isCurrent: () => true);
    await expectLater(
      upload([_File('a', 1), _File('b', maxMobileWorkspaceUploadBytes + 1)]),
      throwsStateError,
    );
    expect(client.uploads, isEmpty);
    await expectLater(upload([_File('a', 1)]), throwsStateError);
    expect(client.uploads, ['docs/a']);
  });
}
