part of 'workspace_git_diff_surface_test.dart';

void _registerWorkspaceGitDiffNavigationTests() {
  testWidgets('diff starts at first change; arrows navigate both layouts', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = GitDiffResult(
        files: [
          GitDiffFile(
            path: 'lib/nav.dart',
            area: .staged,
            status: .modified,
            lines: [
              for (var i = 0; i < 75; i++) GitDiffLine.context(' before $i'),
              const GitDiffLine.hunk('@@ -76,1 +76,1 @@'),
              const GitDiffLine.deletion('-old first'),
              const GitDiffLine.addition('+new first'),
              for (var i = 0; i < 85; i++) GitDiffLine.context(' between $i'),
              const GitDiffLine.hunk('@@ -162,1 +162,1 @@'),
              const GitDiffLine.deletion('-old second'),
              const GitDiffLine.addition('+new second'),
            ],
          ),
        ],
      );
    await _pumpDiffSurface(
      tester,
      backend: backend,
      tab: _diffTab(
        filePath: 'lib/nav.dart',
        title: 'nav.dart staged',
        area: .staged,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('1/2'), findsOneWidget);
    final unified = tester
        .widget<ListView>(
          find.byKey(const ValueKey<String>('git-diff-single-column-list')),
        )
        .controller!;
    expect(
      unified.offset,
      greaterThan(0),
      reason: 'opening a diff should reveal the first changed hunk',
    );
    final initial = unified.offset;
    await tester.tap(find.byTooltip('Next Difference'));
    await tester.pumpAndSettle();
    expect(find.text('2/2'), findsOneWidget);
    expect(unified.offset, greaterThan(initial));
    await tester.tap(find.byTooltip('Previous Difference'));
    await tester.pumpAndSettle();
    expect(find.text('1/2'), findsOneWidget);
    expect(unified.offset, lessThan(initial + 100));
    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pumpAndSettle();
    expect(find.text('1/2'), findsOneWidget);
    final side = tester
        .widget<ListView>(
          find.byKey(const ValueKey<String>('git-diff-side-by-side-left-list')),
        )
        .controller!;
    expect(side.offset, greaterThan(0));
    final first = side.offset;
    await tester.tap(find.byTooltip('Next Difference'));
    await tester.pumpAndSettle();
    expect(find.text('2/2'), findsOneWidget);
    expect(side.offset, greaterThan(first));
    await tester.tap(find.byTooltip('Previous Difference'));
    await tester.pumpAndSettle();
    expect(find.text('1/2'), findsOneWidget);
  });

  testWidgets('switching back to a diff tab restores the scrolled place', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = GitDiffResult(
        files: [
          GitDiffFile(
            path: 'lib/nav.dart',
            area: .staged,
            status: .modified,
            lines: [
              for (var i = 0; i < 75; i++) GitDiffLine.context(' before $i'),
              const GitDiffLine.hunk('@@ -76,1 +76,1 @@'),
              const GitDiffLine.deletion('-old first'),
              const GitDiffLine.addition('+new first'),
              for (var i = 0; i < 85; i++) GitDiffLine.context(' between $i'),
              const GitDiffLine.hunk('@@ -162,1 +162,1 @@'),
              const GitDiffLine.deletion('-old second'),
              const GitDiffLine.addition('+new second'),
            ],
          ),
        ],
      );
    final tab = _diffTab(
      filePath: 'lib/nav.dart',
      title: 'nav.dart staged',
      area: .staged,
    );
    final bucket = PageStorageBucket();
    Future<void> show({required bool mounted}) {
      return _pumpDiffSurface(
        tester,
        backend: backend,
        tab: tab,
        pageStorageBucket: bucket,
        mountSurface: mounted,
      );
    }

    await show(mounted: true);
    await tester.pumpAndSettle();
    final unified = tester
        .widget<ListView>(
          find.byKey(const ValueKey<String>('git-diff-single-column-list')),
        )
        .controller!;
    final first = unified.offset;
    expect(first, greaterThan(0));
    await tester.tap(find.byTooltip('Next Difference'));
    await tester.pumpAndSettle();
    expect(find.text('2/2'), findsOneWidget);
    final atNext = unified.offset;
    final parkedAt = atNext - 70;
    expect(parkedAt, greaterThan(first + 50));
    unified.jumpTo(parkedAt);
    await tester.pump();
    expect(unified.offset, closeTo(parkedAt, 1));

    await show(mounted: false);
    await tester.pump();
    await show(mounted: true);
    await tester.pumpAndSettle();

    expect(find.text('2/2'), findsOneWidget);
    final restored = tester
        .widget<ListView>(
          find.byKey(const ValueKey<String>('git-diff-single-column-list')),
        )
        .controller!
        .offset;
    expect(
      restored,
      closeTo(parkedAt, 4),
      reason: 'switching back should return to the last scroll place',
    );
    expect(
      restored,
      greaterThan(first + 50),
      reason: 'switching back should not jump to the first difference',
    );
  });
}
