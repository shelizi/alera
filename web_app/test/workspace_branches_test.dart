import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branches.dart';
import 'package:alera_web/src/features/workbench/presentation/branch_control.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

final _oid = 'a' * 40;

WorkspaceSummary _workspace(String id, String branch) => .fromJson({
  'id': id,
  'projectId': 'project',
  'name': id,
  'path': '/$id',
  'branch': branch,
  'status': 'active',
});

final _workspaces = [_workspace('here', 'main'), _workspace('there', 'taken')];

MobileWorkspaceGitHistory _names(
  List<String> local,
  List<String> remote,
) => MobileWorkspaceGitHistory(
  commits: const [],
  refs: [
    for (final name in local) .new(name: name, commitId: _oid, remote: false),
    for (final name in remote) .new(name: name, commitId: _oid, remote: true),
  ],
  truncated: true,
  branch: 'main',
);

MobileLocalBranchCatalog _catalog(
  List<String> local, {
  bool truncated = false,
}) => .new(
  workspaceId: 'here',
  projectId: 'project',
  instanceId: 'instance',
  branch: 'main',
  headOid: _oid,
  operationInProgress: false,
  truncated: truncated,
  items: [
    for (final name in local)
      .new(name: name, oid: _oid, protected: name == 'main', merged: true),
  ],
  remoteItems: const [],
);

class _FakeClient extends Fake implements MobileRuntimeClient {
  var catalog = Completer<MobileLocalBranchCatalog>();
  int catalogs = 0;
  int names = 0;

  @override
  bool get supportsWorkspaceGitBranchManage => true;
  @override
  bool get supportsWorkspaceBranchSwitch => true;
  @override
  bool get supportsProjectGitFavorites => false;

  @override
  Future<MobileLocalBranchCatalog> loadWorkspaceGitBranches(String id) {
    catalogs++;
    return catalog.future;
  }

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistoryPage(
    String workspaceId, {
    required MobileGitBranchScope scope,
    MobileGitSelectedBranch? selectedBranch,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    names++;
    return _names(['main', 'taken', 'topic'], ['origin/remote']);
  }
}

void main() {
  test('names stand in for what the catalog does not have', () {
    final names = _names(
      ['main', 'taken', 'topic', 'z'],
      ['origin/HEAD', 'origin/z'],
    );
    BranchListing? merge(MobileLocalBranchCatalog? catalog) =>
        .merge(names: names, catalog: catalog, workspaces: _workspaces);
    List<String> local(BranchListing? listing) => [
      for (final branch in listing!.local) branch.name,
    ];
    expect(
      BranchListing.merge(names: null, catalog: null, workspaces: const []),
      isNull,
    );
    final early = merge(null);
    expect(local(early), ['main', 'taken', 'topic', 'z']);
    expect(early!.remote.single.name, 'origin/z');
    expect(early.current, 'main');
    expect(early.find('taken')!.workspaceId, 'there');
    // A complete catalog is all there is, a cut one is filled up.
    expect(local(merge(_catalog(['main', 'topic']))), ['main', 'topic']);
    final cut = merge(_catalog(['main', 'topic'], truncated: true));
    expect(local(cut), ['main', 'taken', 'topic', 'z']);
    expect(cut!.find('topic')!.merged, isTrue);
    expect(cut.find('z')!.merged, isFalse);
  });

  testWidgets('branches can be chosen before the Host has compared them', (
    tester,
  ) async {
    final client = _FakeClient();
    String? opened;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          hostConnectionProvider.overrideWithBuild((_, _) async => client),
          workspaceSyncStateProvider.overrideWith((_, _) async => null),
          hostCatalogProvider.overrideWith(
            (_, _) async =>
                HostCatalog(projects: const [], workspaces: _workspaces),
          ),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: Align(
              alignment: .bottomRight,
              child: BranchControl(
                runtimeId: 'host',
                workspace: _workspaces.first,
                onOpenWorkspace: (id) => opened = id,
              ),
            ),
          ),
        ),
      ),
    );
    Future<void> settle() async {
      for (var i = 0; i < 8; i++) {
        await tester.pump(const Duration(milliseconds: 60));
      }
    }

    OutlinedButton create() => tester.widget(
      find.ancestor(
        of: find.text('Create Local Branch'),
        matching: find.bySubtype<OutlinedButton>(),
      ),
    );

    await settle();
    // Resting the mouse there reads the names only.
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(find.text('main')));
    await settle();
    expect((client.names, client.catalogs), (1, 0));

    await tester.tap(find.text('main'));
    await settle();
    expect(find.text('topic'), findsOneWidget);
    expect(client.catalogs, 1);
    expect(create().onPressed, isNull);
    await tester.tap(find.text('taken'));
    await settle();
    expect(opened, 'there');

    // Closed meanwhile, the slow answer is still used. The list shows it at
    // once while it is read again.
    client.catalog.complete(_catalog(['main', 'taken', 'topic']));
    await settle();
    client.catalog = Completer();
    await tester.tap(find.text('main'));
    await settle();
    expect(find.text('topic'), findsOneWidget);
    expect(create().onPressed, isNotNull);
    expect(client.catalogs, 2);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(minutes: 6));
  });
}
