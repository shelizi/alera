import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:flutter/material.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_branch_picker.dart';
import 'package:flutter_test/flutter_test.dart';

class _FavoritesClient implements MobileProjectBranchFavoritesClient {
  _FavoritesClient({this.supported = true});
  final bool supported;
  List<String> branches = ['feature/zeta', 'desktop/remote-only'];
  final writes = <List<String>>[];
  bool reject = false;
  int loads = 0;

  @override
  bool get supportsProjectGitFavorites => supported;

  @override
  Future<MobileProjectBranchFavorites> loadProjectGitFavorites(
    String projectId,
  ) async {
    loads++;
    expect(projectId, 'p1');
    return MobileProjectBranchFavorites(
      scopeKey: '["p1",null]',
      branches: List.of(branches),
    );
  }

  @override
  Future<MobileProjectBranchFavorites> compareAndSetProjectGitFavorites({
    required String projectId,
    required MobileProjectBranchFavorites expected,
    required List<String> value,
  }) async {
    expect(projectId, 'p1');
    expect(expected.scopeKey, '["p1",null]');
    expect(expected.branches, branches);
    writes.add(List.of(value));
    if (reject) throw StateError('revision conflict');
    branches = List.of(value);
    return MobileProjectBranchFavorites(
      scopeKey: expected.scopeKey,
      branches: List.of(branches),
    );
  }
}

Future<void> _mount(WidgetTester tester, _FavoritesClient client) async {
  await tester.pumpWidget(
    MaterialApp(
      home: WorkspaceBranchPickerScreen(
        projectId: 'p1',
        localBranches: const [
          'main',
          'feature/alpha',
          'feature/zeta',
          'fix/nested/bug',
        ],
        currentBranch: 'main',
        workspaces: const [],
        favoritesClient: client,
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'locale switch preserves filtered branches without mutating favorites',
    (tester) async {
      final locale = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(locale.dispose);
      final client = _FavoritesClient();
      final picker = WorkspaceBranchPickerScreen(
        projectId: 'p1',
        localBranches: const ['main', 'fix/nested/bug'],
        currentBranch: 'main',
        workspaces: const [],
        favoritesClient: client,
      );
      await tester.pumpWidget(
        ValueListenableBuilder<Locale>(
          valueListenable: locale,
          builder: (_, value, _) => MaterialApp(
            locale: value,
            supportedLocales: mobileSupportedLocales,
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: picker,
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'nested/bug');
      await tester.pumpAndSettle();
      locale.value = const Locale('zh', 'TW');
      await tester.pumpAndSettle();
      expect(find.text('搜尋本機分支'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('branch-fix/nested/bug')),
        findsOneWidget,
      );
      expect(find.byKey(const ValueKey('branch-main')), findsNothing);
      expect(find.byTooltip('收藏 fix/nested/bug'), findsOneWidget);
      expect(client.loads, 1);
      expect(client.writes, isEmpty);
    },
  );
  test(
    'tree preserves full names and expands only matching or opened paths',
    () {
      final branches = [
        'main',
        'feature/ui/alpha',
        'feature/ui/beta',
        'fix/bug',
      ];
      final closed = buildWorkspaceBranchTree(
        branches,
        query: '',
        expandedFolders: {},
      );
      expect(closed.map((row) => row.path), ['feature', 'fix', 'main']);
      final open = buildWorkspaceBranchTree(
        branches,
        query: '',
        expandedFolders: {'feature', 'feature/ui'},
      );
      expect(open.map((row) => row.path), [
        'feature',
        'feature/ui',
        'feature/ui/alpha',
        'feature/ui/beta',
        'fix',
        'main',
      ]);
      final found = buildWorkspaceBranchTree(
        branches,
        query: 'BETA',
        expandedFolders: {},
      );
      expect(found.map((row) => row.path), [
        'feature',
        'feature/ui',
        'feature/ui/beta',
      ]);
      expect(found.last.depth, 2);
      expect(found.last.folder, false);
    },
  );

  test(
    'favorites parser refuses incorrect project scopes and duplicate values',
    () {
      expect(
        () => MobileProjectBranchFavorites.fromJson({
          'scopeKey': '["p2",null]',
          'branches': ['main'],
        }, 'p1'),
        throwsFormatException,
      );
      expect(
        () => MobileProjectBranchFavorites.fromJson({
          'scopeKey': '["p1",null]',
          'branches': ['main', 'main'],
        }, 'p1'),
        throwsFormatException,
      );
      final snapshot = MobileProjectBranchFavorites.fromJson({
        'scopeKey': '["p1",null]',
        'branches': ['main'],
      }, 'p1');
      expect(snapshot.branches, ['main']);
    },
  );

  testWidgets(
    'tree favorites update shared scope without losing hidden desktop refs',
    (tester) async {
      final client = _FavoritesClient();
      await _mount(tester, client);
      expect(find.text('Favorite branches'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('favorite-feature/zeta')),
        findsOneWidget,
      );
      expect(find.text('Current branch'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('folder-feature')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('branch-feature/alpha')),
        findsOneWidget,
      );
      await tester.tap(find.byTooltip('Favorite feature/alpha'));
      await tester.pumpAndSettle();
      expect(client.writes.single, [
        'feature/zeta',
        'desktop/remote-only',
        'feature/alpha',
      ]);
      expect(
        find.byKey(const ValueKey('favorite-feature/alpha')),
        findsOneWidget,
      );
      await tester.tap(find.text('Favorites only'));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('folder-feature')), findsNothing);
    },
  );

  testWidgets(
    'conflict disables editing until refreshed, never retries old writes',
    (tester) async {
      final client = _FavoritesClient()..reject = true;
      await _mount(tester, client);
      await tester.tap(find.byTooltip('Favorite main'));
      await tester.pumpAndSettle();
      expect(
        find.text('Favorite change not confirmed. Refresh before retrying.'),
        findsOneWidget,
      );
      expect(client.writes, hasLength(1));
      expect(
        tester
            .widget<IconButton>(
              find.byWidgetPredicate(
                (widget) =>
                    widget is IconButton && widget.tooltip == 'Favorite main',
              ),
            )
            .onPressed,
        isNull,
      );
      await tester.tap(find.byTooltip('Refresh shared favorites'));
      await tester.pumpAndSettle();
      expect(client.loads, 2);
      expect(client.writes, hasLength(1));
    },
  );

  testWidgets(
    'older hosts retain local branch tree without favorites requests',
    (tester) async {
      final client = _FavoritesClient(supported: false);
      await _mount(tester, client);
      expect(client.loads, 0);
      expect(find.byTooltip('Refresh shared favorites'), findsNothing);
      await tester.enterText(find.byType(TextField), 'nested/bug');
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('branch-fix/nested/bug')),
        findsOneWidget,
      );
    },
  );
  test('searches local branches case-insensitively without duplicates', () {
    expect(
      findWorkspaceBranches([
        'feature/alpha',
        'main',
        'feature/alpha',
        'Fix/Beta',
      ], 'FE'),
      ['feature/alpha'],
    );
    expect(findWorkspaceBranches(['main', 'Fix/Beta'], ''), [
      'Fix/Beta',
      'main',
    ]);
  });

  test('only reuses an active workspace from the same project and branch', () {
    WorkspaceSummary workspace(
      String id,
      String projectId, {
      bool archived = false,
    }) => WorkspaceSummary(
      id: id,
      projectId: projectId,
      name: id,
      path: 'example/$id',
      branch: 'feature/alpha',
      archivedAt: archived ? DateTime.utc(2026) : null,
    );
    final foreign = workspace('foreign', 'p2');
    final archived = workspace('archived', 'p1', archived: true);
    final active = workspace('active', 'p1');
    expect(
      findExistingBranchWorkspace(
        [foreign, archived, active],
        'p1',
        'feature/alpha',
      ),
      same(active),
    );
    expect(
      findExistingBranchWorkspace([foreign], 'p1', 'feature/alpha'),
      isNull,
    );
    expect(findExistingBranchWorkspace([active], 'p1', 'feature/beta'), isNull);
  });
}
