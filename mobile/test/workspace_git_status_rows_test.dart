import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_rows.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> _pump(WidgetTester tester, Widget child) async {
  tester.view.physicalSize = const Size(280, 600);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: buildAleraMobileDarkTheme(),
      home: Scaffold(body: ListView(children: [child])),
    ),
  );
}

void main() {
  test('paths split into folder and name, keeping an untracked folder', () {
    expect(splitGitChangePath('a.txt'), (folder: '', name: 'a.txt'));
    expect(splitGitChangePath('src/a.txt'), (folder: 'src', name: 'a.txt'));
    expect(splitGitChangePath('new/'), (folder: '', name: 'new/'));
    expect(splitGitChangePath('.claude/worktrees/bots/'), (
      folder: '.claude/worktrees',
      name: 'bots/',
    ));
  });

  testWidgets('repository actions share one row and stay reachable', (
    tester,
  ) async {
    final calls = <String>[];
    await _pump(
      tester,
      GitRepositoryBar(
        branch: 'feat/a-long-branch-name-that-wraps-20261224',
        busy: false,
        onSwitch: () => calls.add('switch'),
        onSync: () => calls.add('sync'),
        actions: [
          (
            icon: Icons.inventory_2_outlined,
            label: 'Git Stash',
            onSelected: () => calls.add('stash'),
          ),
        ],
      ),
    );
    expect(tester.getSize(find.byType(GitRepositoryBar)).height, 48);
    await tester.tap(find.byTooltip('Switch'));
    await tester.tap(find.byTooltip('Remote Sync'));
    await tester.tap(find.byTooltip('More Git Actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Git Stash'));
    await tester.pumpAndSettle();
    expect(calls, ['switch', 'sync', 'stash']);
    expect(tester.takeException(), isNull);
  });

  testWidgets('busy repository bar disables every action', (tester) async {
    var calls = 0;
    await _pump(
      tester,
      GitRepositoryBar(
        branch: 'main',
        busy: true,
        onSwitch: () => calls++,
        onSync: () => calls++,
        actions: [
          (icon: Icons.sell, label: 'Git tags', onSelected: () => calls++),
        ],
      ),
    );
    await tester.tap(find.byTooltip('Switch'));
    await tester.tap(find.byTooltip('Remote Sync'));
    await tester.tap(find.byTooltip('More Git Actions'));
    await tester.pumpAndSettle();
    expect(calls, 0);
    expect(find.text('Git tags'), findsNothing);
  });

  testWidgets('changed file shows its name above status and folder', (
    tester,
  ) async {
    await _pump(
      tester,
      GitChangedFileTile(
        item: MobileWorkspaceGitStatusEntry(
          relativePath: '.claude/worktrees/bots/',
          status: 'added',
          untracked: true,
          staged: false,
          unstaged: true,
        ),
        actions: [IconButton(onPressed: () {}, icon: const Icon(Icons.add))],
        onTap: () {},
        onLongPress: null,
      ),
    );
    expect(find.text('bots/'), findsOneWidget);
    expect(find.text('Untracked · .claude/worktrees'), findsOneWidget);
    expect(tester.getSize(find.byType(ListTile)).height, lessThanOrEqualTo(60));
    expect(tester.takeException(), isNull);
  });
}
