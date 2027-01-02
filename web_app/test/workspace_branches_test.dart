import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branches.dart';
import 'package:alera_web/src/features/workbench/presentation/branch_control.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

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

class _FavoritesClient extends _FakeClient {
  var favorites = const <String>[];

  @override
  bool get supportsProjectGitFavorites => true;
  @override
  bool get supportsWorkspaceGitIntegrate => false;
  @override
  Stream<MobileRuntimeEvent> get events => const Stream.empty();

  MobileProjectBranchFavorites get _shared =>
      .new(scopeKey: 'project', branches: favorites);

  @override
  Future<MobileProjectBranchFavorites> loadProjectGitFavorites(
    String projectId,
  ) async => _shared;

  @override
  Future<MobileProjectBranchFavorites> compareAndSetProjectGitFavorites({
    required String projectId,
    required MobileProjectBranchFavorites expected,
    required List<String> value,
  }) async {
    favorites = value;
    return _shared;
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

  for (final hold in [false, true]) {
    testWidgets(
      'favorites change without closing the list, ${hold ? 'held' : 'clicked'}',
      (tester) async {
        debugDefaultTargetPlatformOverride = hold ? .android : .linux;
        final client = _FavoritesClient()
          ..catalog.complete(_catalog(['main', 'topic']));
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
                    onOpenWorkspace: (_) {},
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

        // The tooltip of the row shows the name a second time.
        final row = find.widgetWithText(InkWell, 'topic');

        Future<void> openMenu() async {
          if (hold) {
            await tester.longPress(row);
          } else {
            await tester.tap(
              row,
              buttons: kSecondaryButton,
              kind: PointerDeviceKind.mouse,
            );
          }
          await settle();
        }

        await settle();
        await tester.tap(find.text('main'));
        await settle();

        // Escape and a click elsewhere close the menu only.
        await openMenu();
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await settle();
        expect(find.text('Add to Favorites'), findsNothing);
        expect(row, findsOneWidget);
        await openMenu();
        await tester.tapAt(const Offset(4, 4));
        await settle();
        expect(find.text('Add to Favorites'), findsNothing);
        expect(row, findsOneWidget);

        await openMenu();
        await tester.tap(find.text('Add to Favorites'));
        await settle();
        expect(client.favorites, ['topic']);
        expect(find.byIcon(LucideIcons.star), findsOneWidget);

        await openMenu();
        await tester.tap(find.text('Remove From Favorites'));
        await settle();
        expect(client.favorites, isEmpty);
        expect(find.byIcon(LucideIcons.star), findsNothing);
        expect(row, findsOneWidget);

        // With no menu open, a click elsewhere closes the list again.
        await tester.tapAt(const Offset(4, 4));
        await settle();
        expect(row, findsNothing);
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox());
        await tester.pump(const Duration(minutes: 6));
        debugDefaultTargetPlatformOverride = null;
      },
    );
  }

  testWidgets('hides Git Graph button when callback or branch is absent', (
    tester,
  ) async {
    final client = _FakeClient();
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
            body: Column(
              children: [
                BranchControl(
                  runtimeId: 'host',
                  workspace: _workspace('here', 'main'),
                  onOpenWorkspace: (_) {},
                ),
                BranchControl(
                  runtimeId: 'host',
                  workspace: WorkspaceSummary.fromJson({
                    'id': 'nogit',
                    'projectId': 'project',
                    'name': 'nogit',
                    'path': '/nogit',
                    'status': 'active',
                  }),
                  onOpenWorkspace: (_) {},
                  onOpenCommitGraph: () {},
                ),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey<String>('workspace-git-graph-status')),
      findsNothing,
    );
  });

  testWidgets(
    'opens Git Graph without opening branch list and survives narrow width',
    (tester) async {
      final client = _FakeClient();
      var opened = 0;
      const longBranch = 'feature/very-long-branch-name-for-narrow-status-bar';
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
                alignment: Alignment.bottomRight,
                child: SizedBox(
                  width: 96,
                  child: BranchControl(
                    runtimeId: 'host',
                    workspace: _workspace('here', longBranch),
                    onOpenWorkspace: (_) {},
                    onOpenCommitGraph: () => opened += 1,
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      final graphButton = find.byKey(
        const ValueKey<String>('workspace-git-graph-status'),
      );
      expect(graphButton, findsOneWidget);
      await tester.tap(graphButton);
      await tester.pumpAndSettle();
      expect(opened, 1);
      expect(client.catalogs, 0);
    },
  );
}
