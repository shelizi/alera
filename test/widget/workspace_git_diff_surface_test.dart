import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/app/providers.dart'
    show WorkbenchController, workbenchControllerProvider;
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_agent_runner.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_errors.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/reading_diff/application/reading_diff_cache.dart';
import 'package:alera/src/features/reading_diff/application/reading_diff_generation_progress.dart';
import 'package:alera/src/features/reading_diff/application/reading_diff_providers.dart';
import 'package:alera/src/features/reading_diff/application/reading_diff_service.dart';
import 'package:alera/src/features/reading_diff/domain/reading_diff_models.dart';
import 'package:alera/src/rust/api/reading_diff.dart' as rust;
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart'
    show workspaceFileServiceProvider;
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/source_control_watcher.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/workspace_editor_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_panel.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:code_forge/code_forge.dart' as code_forge;
import 'package:code_forge/src/rust/frb_generated.dart' as code_forge_rust;
import 'package:flutter/foundation.dart'
    show debugDefaultTargetPlatformOverride;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show ExternalLibrary;
import 'package:path/path.dart' as p;

import '../unit/fake_git_backend.dart';
import '../unit/fake_source_control_watcher.dart';

part 'workspace_git_diff_surface_pull_request_cases.dart';
part 'workspace_git_diff_surface_open_path_cases.dart';
part 'workspace_git_diff_surface_reading_diff_cases.dart';
part 'workspace_git_diff_surface_navigation_cases.dart';
part 'workspace_git_diff_surface_horizontal_reset_cases.dart';
part 'workspace_git_diff_surface_reading_diff_support.dart';
part 'workspace_git_diff_surface_test_support.dart';

Set<Color> _textSpanColors(InlineSpan span) {
  final colors = <Color>{};

  void collect(InlineSpan current) {
    if (current case final TextSpan textSpan) {
      final color = textSpan.style?.color;
      if (color != null) colors.add(color);
      for (final child in textSpan.children ?? const <InlineSpan>[]) {
        collect(child);
      }
    }
  }

  collect(span);
  return colors;
}

List<String> _textSpanBackgroundTexts(InlineSpan span) {
  final texts = <String>[];

  void collect(InlineSpan current) {
    if (current case final TextSpan textSpan) {
      final text = textSpan.text;
      if (text != null &&
          text.isNotEmpty &&
          textSpan.style?.backgroundColor != null) {
        texts.add(text);
      }
      for (final child in textSpan.children ?? const <InlineSpan>[]) {
        collect(child);
      }
    }
  }

  collect(span);
  return texts;
}

Set<Color> _textSpanBackgroundColors(InlineSpan span) {
  final colors = <Color>{};

  void collect(InlineSpan current) {
    if (current case final TextSpan textSpan) {
      final color = textSpan.style?.backgroundColor;
      if (color != null) colors.add(color);
      for (final child in textSpan.children ?? const <InlineSpan>[]) {
        collect(child);
      }
    }
  }

  collect(span);
  return colors;
}

void main() {
  test('Git patch header display decodes UTF-8 without changing source', () {
    expect(
      workspaceGitDiffHeaderForDisplay(
        r'diff --git "a/\345\205\254.txt" "b/\345\205\254.txt"',
      ),
      'diff --git a/公.txt b/公.txt',
    );
    expect(
      workspaceGitDiffHeaderForDisplay(r'--- "a/\345\205\254.txt"'),
      '--- a/公.txt',
    );
    expect(
      workspaceGitDiffHeaderForDisplay(r'rename to "my \345\205\254.txt"'),
      'rename to "my 公.txt"',
    );
    for (final source in [
      r'+const literal = "\345\205\254";',
      r'--- "a/\n.txt"',
      r'+++ "b/\777.txt"',
      r'+++ "b/\377.txt"',
      r'+++ "b/\q.txt"',
      r'+++ "b/\000.txt"',
      r'+++ "b/\042.txt"',
    ]) {
      expect(workspaceGitDiffHeaderForDisplay(source), source);
    }
  });

  testWidgets(
    'word wrap supports both read-only diff layouts without reloading',
    (tester) async {
      tester.view.physicalSize = const Size(1000, 760);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final oldLine = "${List<String>.filled(80, 'long text ').join()}before";
      final longLine = "${List<String>.filled(100, 'long text ').join()}after";
      final backend = FakeGitBackend()
        ..gitDiffResult = GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/main.dart',
              area: .staged,
              status: .modified,
              lines: <GitDiffLine>[
                const GitDiffLine.hunk('@@ -1,2 +1,2 @@'),
                GitDiffLine.deletion('-$oldLine'),
                GitDiffLine.addition('+$longLine'),
                const GitDiffLine.context(' tail'),
              ],
            ),
          ],
        );
      final controller = _GitDiffSurfaceTestController(
        initialViewPrefs: WorkbenchViewPrefs.defaults.copyWith(
          gitDiffContentMode: .diffOnly,
        ),
      );
      await _pumpDiffSurface(
        tester,
        backend: backend,
        controller: controller,
        tab: _diffTab(
          filePath: 'lib/main.dart',
          title: 'main.dart staged',
          area: .staged,
        ),
      );
      await tester.pumpAndSettle();
      final horizontal = find.byKey(
        const ValueKey<String>('git-diff-single-column-x-scrollbar'),
      );
      expect(horizontal, findsOneWidget);
      final originalDiffCalls = backend.calls
          .where((call) => call.method == 'diff')
          .length;
      Finder textLine(String value) => find.byWidgetPredicate(
        (widget) =>
            widget is Text &&
            widget.textSpan?.toPlainText().contains(value) == true,
      );
      final line = textLine(longLine);
      expect(line, findsOneWidget);
      final unwrappedHeight = tester.getSize(line).height;
      await tester.tap(find.byTooltip('Enable Word Wrap'));
      await tester.pumpAndSettle();
      expect(horizontal, findsNothing);
      expect(find.byTooltip('Disable Word Wrap'), findsOneWidget);
      expect(tester.widget<Text>(line).softWrap, isTrue);
      expect(tester.getSize(line).height, greaterThan(unwrappedHeight));
      expect(
        backend.calls.where((call) => call.method == 'diff').length,
        originalDiffCalls,
      );

      await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
      await tester.pumpAndSettle();
      final wrappedList = find.byKey(
        const ValueKey<String>('git-diff-wrapped-side-by-side-scrollbar'),
      );
      expect(wrappedList, findsOneWidget);
      expect(
        find.byKey(
          const ValueKey<String>('git-diff-side-by-side-left-x-scrollbar'),
        ),
        findsNothing,
      );
      expect(tester.widget<Text>(line).softWrap, isTrue);
      final longRow = find.ancestor(
        of: line,
        matching: find.byWidgetPredicate(
          (widget) =>
              widget.key is ValueKey<String> &&
              (widget.key as ValueKey<String>).value.startsWith(
                'git-diff-wrapped-row-',
              ),
        ),
      );
      expect(longRow, findsOneWidget);
      expect(
        find.descendant(of: longRow, matching: textLine(oldLine)),
        findsOneWidget,
      );
      expect(tester.getSize(longRow).height, greaterThan(unwrappedHeight));
      await tester.tap(find.byTooltip('Disable Word Wrap'));
      await tester.pumpAndSettle();
      expect(wrappedList, findsNothing);
      expect(
        find.byKey(
          const ValueKey<String>('git-diff-side-by-side-left-x-scrollbar'),
        ),
        findsOneWidget,
      );
      expect(
        backend.calls.where((call) => call.method == 'diff').length,
        originalDiffCalls,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'source control file click renders and switches its full-file diff',
    (tester) async {
      tester.view.physicalSize = const Size(1300, 760);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      const original =
          'start\nkeep one\nold three\nkeep four\nkeep five\ntail\n';
      const updated =
          'start\nkeep one\nnew three\nkeep four\nkeep five\ntail\n';
      final backend = FakeGitBackend()
        ..gitRepositoryStateResult = const GitRepositoryState(branch: 'main')
        ..gitStatusResult = const GitStatusResult(
          entries: <GitChangeEntry>[
            GitChangeEntry(
              path: 'lib/real.dart',
              area: .staged,
              status: .modified,
            ),
          ],
        )
        ..gitDiffResult = const GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/real.dart',
              area: .staged,
              status: .modified,
              lines: <GitDiffLine>[
                GitDiffLine.hunk('@@ -2,3 +2,3 @@'),
                GitDiffLine.context(' keep one'),
                GitDiffLine.deletion('-old three'),
                GitDiffLine.addition('+new three'),
                GitDiffLine.context(' keep four'),
              ],
            ),
          ],
        )
        ..diffBlobBytesBySide[(filePath: 'lib/real.dart', oldSide: true)] =
            Uint8List.fromList(original.codeUnits)
        ..diffBlobBytesBySide[(filePath: 'lib/real.dart', oldSide: false)] =
            Uint8List.fromList(updated.codeUnits);
      final workspace = _workspace();
      WorkspaceTabRecord? selectedTab;
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            gitBackendProvider.overrideWithValue(backend),
            workspaceFileServiceProvider.overrideWithValue(
              _DiffEncodingFileService(),
            ),
            sourceControlWatcherProvider.overrideWithValue(
              FakeSourceControlWatcher(),
            ),
            settingsControllerProvider.overrideWithValue(.defaults),
          ],
          child: MaterialApp(
            home: Scaffold(
              body: StatefulBuilder(
                builder: (context, update) => Row(
                  children: <Widget>[
                    SizedBox(
                      width: 340,
                      child: WorkspaceGitDiffPanel(
                        workspace: workspace,
                        sourceControlScope: WorkspaceSourceControlScope(
                          workspaceId: workspace.id,
                          workspacePath: workspace.path,
                          path: workspace.path,
                        ),
                        viewMode: .flat,
                        onViewModeChanged: (_) {},
                        groupMode: .byArea,
                        onGroupModeChanged: (_) {},
                        onOpenGitDiff:
                            ({
                              area,
                              relativePath,
                              gitDiffRoot,
                              required scope,
                              bool preview = false,
                            }) async {
                              expect(area, GitChangeArea.staged);
                              expect(relativePath, 'lib/real.dart');
                              expect(scope, WorkspaceGitDiffScope.file);
                              update(
                                () => selectedTab = _diffTab(
                                  filePath: relativePath,
                                  area: area,
                                  title: 'real.dart staged',
                                  gitDiffRoot: gitDiffRoot,
                                ),
                              );
                            },
                        onOpenGitCommitDiff: ({
                          relativePath,
                          oldPath,
                          required scope,
                          gitDiffRoot,
                          required commitOid,
                          parentOid,
                          required compareRef,
                          subject,
                          message,
                          bool preview = false,
                        }) async {},
                      ),
                    ),
                    Expanded(
                      child: selectedTab == null
                          ? const SizedBox.shrink()
                          : WorkspaceGitDiffSurface(
                              workspace: workspace,
                              tab: selectedTab!,
                            ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('lib/real.dart'), findsOneWidget);
      expect(find.text('new three'), findsNothing);

      await tester.tap(find.text('lib/real.dart'));
      await tester.pumpAndSettle();
      expect(
        backend.calls.any(
          (call) =>
              call.method == 'diff' &&
              call.args['filePath'] == 'lib/real.dart' &&
              call.args['area'] == GitChangeArea.staged,
        ),
        isTrue,
      );
      expect(find.text('start'), findsOneWidget);
      expect(find.text('tail'), findsOneWidget);
      expect(find.text('old three'), findsOneWidget);
      expect(find.text('new three'), findsOneWidget);

      await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
      await tester.pumpAndSettle();
      expect(find.text('keep five'), findsNWidgets(2));
      expect(find.text('old three'), findsOneWidget);
      expect(find.text('new three'), findsOneWidget);

      await tester.tap(find.byTooltip('Switch to Diff Only'));
      await tester.pumpAndSettle();
      expect(find.text('tail'), findsNothing);
      expect(find.text('old three'), findsOneWidget);
      expect(find.text('new three'), findsOneWidget);
    },
  );

  _registerWorkspaceGitDiffSurfacePullRequestTests();
  _registerWorkspaceGitDiffSurfaceReadingDiffTests();
  _registerWorkspaceGitDiffNavigationTests();
  _registerWorkspaceGitDiffHorizontalResetTests();
  testWidgets('read-only diff scrolls past the final line in both layouts', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/tail.dart',
            area: .staged,
            status: .modified,
            lines: <GitDiffLine>[
              const GitDiffLine.hunk('@@ -1,80 +1,80 @@'),
              for (var i = 0; i < 80; i++) GitDiffLine.addition('+line $i'),
            ],
          ),
        ],
      );
    await _pumpDiffSurface(
      tester,
      backend: backend,
      tab: _diffTab(
        filePath: 'lib/tail.dart',
        area: .staged,
        title: 'tail.dart staged',
      ),
    );
    await tester.pumpAndSettle();

    final singleFinder = find.byKey(
      const ValueKey<String>('git-diff-single-column-list'),
    );
    expect(singleFinder, findsOneWidget);
    final single = tester.widget<ListView>(singleFinder);
    expect(
      (single.padding! as EdgeInsets).bottom,
      workspaceEditorBottomScrollPadding,
    );
    final scroll = single.controller!;
    expect(scroll.position.maxScrollExtent, greaterThan(0));
    scroll.jumpTo(scroll.position.maxScrollExtent);
    await tester.pumpAndSettle();
    expect(
      scroll.position.pixels,
      closeTo(scroll.position.maxScrollExtent, 0.5),
    );
    final lastLine = find.text('+line 79');
    expect(lastLine, findsOneWidget);
    // Prove the last row is not clipped by the viewport's bottom edge: a
    // separate inset remains available beneath the rendered final line.
    expect(
      tester.getBottomLeft(lastLine).dy,
      lessThanOrEqualTo(
        tester.getBottomLeft(singleFinder).dy -
            workspaceEditorBottomScrollPadding +
            2,
      ),
    );

    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pumpAndSettle();
    for (final side in <String>['left', 'right']) {
      final list = tester.widget<ListView>(
        find.byKey(ValueKey<String>('git-diff-side-by-side-$side-list')),
      );
      expect(
        (list.padding! as EdgeInsets).bottom,
        workspaceEditorBottomScrollPadding,
        reason: '$side diff pane',
      );
    }
  });

  testWidgets('diff surface caps rendered line previews', (tester) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/large.dart',
            area: .unstaged,
            status: .modified,
            lines: List<GitDiffLine>.generate(
              5000,
              (index) => GitDiffLine.addition('+line $index'),
            ),
            added: 6005,
            removed: 0,
            linePreviewTruncated: true,
          ),
        ],
      );

    await _pumpDiffSurface(tester, backend: backend);
    await tester.pumpAndSettle();

    expect(find.text('+line 0'), findsOneWidget);
    expect(find.text('+line 5000'), findsNothing);
    expect(find.text('+line 6000'), findsNothing);
    // Initial navigation may reveal the first changed row below the file
    // header. Scroll back to its header when checking the file-wide count.
    final list = tester.widget<ListView>(
      find.byKey(const ValueKey<String>('git-diff-single-column-list')),
    );
    list.controller!.jumpTo(0);
    await tester.pumpAndSettle();
    expect(find.text('+6005'), findsOneWidget);
    expect(find.text('-0'), findsNothing);

    await tester.dragUntilVisible(
      find.text('Diff line preview truncated.'),
      find.byType(ListView),
      const Offset(0, -1600),
      maxIteration: 80,
    );
    await tester.pumpAndSettle();

    expect(find.text('Diff line preview truncated.'), findsOneWidget);
    expect(find.text('+line 5000'), findsNothing);
    expect(find.text('+line 6000'), findsNothing);
  });

  testWidgets('diff preview renders before full-file hydration completes', (
    tester,
  ) async {
    final backend = _BlockingDiffBlobBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/first.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[GitDiffLine.addition('+first diff')],
          ),
          GitDiffFile(
            path: 'lib/second.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[GitDiffLine.addition('+second diff')],
          ),
        ],
      );
    final firstOldSideGate = Completer<void>();
    backend.gates[(filePath: 'lib/first.dart', oldSide: true)] =
        firstOldSideGate;

    await _pumpDiffSurface(tester, backend: backend);
    await tester.pump();

    expect(find.text('+first diff'), findsOneWidget);
    expect(find.text('+second diff'), findsOneWidget);
    expect(
      backend.started,
      contains((filePath: 'lib/first.dart', oldSide: true)),
    );
    expect(
      backend.started.where((request) => request.filePath == 'lib/second.dart'),
      isEmpty,
    );

    firstOldSideGate.complete();
    await tester.pumpAndSettle();

    expect(
      backend.started.where((request) => request.filePath == 'lib/second.dart'),
      isNotEmpty,
    );
  });

  testWidgets('all diffs render the first file before later files load', (
    tester,
  ) async {
    final backend = _ProgressiveAllDiffBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/first.dart',
            area: .unstaged,
            status: .modified,
          ),
          GitChangeEntry(
            path: 'lib/second.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      )
      ..diffByFile['lib/first.dart'] = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/first.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[GitDiffLine.addition('+first diff')],
          ),
        ],
      )
      ..diffByFile['lib/second.dart'] = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/second.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[GitDiffLine.addition('+second diff')],
          ),
        ],
      );
    final secondFileGate = Completer<void>();
    backend.gates['lib/second.dart'] = secondFileGate;

    await _pumpDiffSurface(
      tester,
      backend: backend,
      tab: _diffTab(
        scope: .all,
        filePath: null,
        area: null,
        title: 'all changes',
      ),
    );
    await tester.pump();

    expect(find.text('+first diff'), findsOneWidget);
    expect(find.text('+second diff'), findsNothing);
    expect(backend.completedFilePaths, <String>['lib/first.dart']);
    expect(
      backend.calls
          .where((call) => call.method == 'diffAllPage')
          .single
          .args['filePaths'],
      <String>['lib/first.dart'],
    );

    secondFileGate.complete();
    await tester.pumpAndSettle();

    expect(find.text('+second diff'), findsOneWidget);
    expect(backend.completedFilePaths, <String>[
      'lib/first.dart',
      'lib/second.dart',
    ]);
    expect(
      backend.calls
          .where((call) => call.method == 'diffAllPage')
          .last
          .args['filePaths'],
      <String>['lib/second.dart'],
    );
  });

  testWidgets('full-file view includes unchanged lines outside diff hunks', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/large.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -3,2 +3,2 @@'),
              GitDiffLine.deletion('-old three'),
              GitDiffLine.addition('+new three'),
              GitDiffLine.context(' line four'),
            ],
            added: 1,
            removed: 1,
          ),
        ],
      )
      ..diffBlobBytesBySide[(
        filePath: 'lib/large.dart',
        oldSide: false,
      )] = Uint8List.fromList(
        'line one\nline two\nnew three\nline four\nline five\n'.codeUnits,
      );

    await _pumpDiffSurface(tester, backend: backend);
    await tester.pumpAndSettle();

    expect(find.text('line one'), findsOneWidget);
    expect(find.text('line two'), findsOneWidget);
    expect(find.text('old three'), findsOneWidget);
    expect(find.text('new three'), findsOneWidget);
    expect(find.text('line four'), findsOneWidget);
    expect(find.text('line five'), findsOneWidget);
    expect(
      backend.calls
          .where(
            (call) =>
                call.method == 'diffBlobBytes' && call.args['oldSide'] == false,
          )
          .single
          .args,
      containsPair('oldSide', false),
    );
  });

  testWidgets('full-file diff highlights only changed character segments', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/main.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -1,1 +1,1 @@'),
              GitDiffLine.deletion('-const value = 12345;'),
              GitDiffLine.addition('+const value = 12945;'),
            ],
          ),
        ],
      )
      ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
          Uint8List.fromList('const value = 12945;\n'.codeUnits);

    await _pumpDiffSurface(
      tester,
      backend: backend,
      tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
    );
    await tester.pumpAndSettle();

    Text changedText(String text) => tester.widget<Text>(
      find.byWidgetPredicate(
        (widget) => widget is Text && widget.textSpan?.toPlainText() == text,
      ),
    );

    expect(
      _textSpanBackgroundTexts(changedText('const value = 12345;').textSpan!),
      <String>['3'],
    );
    expect(
      _textSpanBackgroundTexts(changedText('const value = 12945;').textSpan!),
      <String>['9'],
    );
    expect(
      _textSpanBackgroundColors(changedText('const value = 12345;').textSpan!),
      contains(AleraTokens.error.withValues(alpha: 0.45)),
    );
    expect(
      _textSpanBackgroundColors(changedText('const value = 12945;').textSpan!),
      contains(AleraTokens.success.withValues(alpha: 0.45)),
    );
  });

  testWidgets('long replacement highlights only actual changed spans', (
    tester,
  ) async {
    final prefix = List<String>.filled(24, 'prefix😀:').join();
    final middle = List<String>.filled(28, ' shared 中間不變文字 😀 / ').join();
    final suffix = List<String>.filled(24, ':suffix').join();
    final oldLine = '${prefix}QQ${middle}XX$suffix';
    final newLine = '${prefix}VV${middle}YY$suffix';
    final backend = FakeGitBackend()
      ..gitDiffResult = GitDiffResult(
        files: [
          GitDiffFile(
            path: 'lib/main.dart',
            area: .staged,
            status: .modified,
            lines: [
              const GitDiffLine.hunk('@@ -1,1 +1,1 @@'),
              GitDiffLine.deletion('-$oldLine'),
              GitDiffLine.addition('+$newLine'),
            ],
          ),
        ],
      );
    final controller = _GitDiffSurfaceTestController(
      initialViewPrefs: WorkbenchViewPrefs.defaults.copyWith(
        gitDiffContentMode: .diffOnly,
      ),
    );
    await _pumpDiffSurface(
      tester,
      backend: backend,
      controller: controller,
      tab: _diffTab(
        filePath: 'lib/main.dart',
        title: 'main.dart staged',
        area: .staged,
      ),
    );
    await tester.pumpAndSettle();
    Text changedText(String text) => tester.widget<Text>(
      find.byWidgetPredicate(
        (widget) => widget is Text && widget.textSpan?.toPlainText() == text,
      ),
    );
    expect(_textSpanBackgroundTexts(changedText('-$oldLine').textSpan!), [
      'QQ',
      'XX',
    ]);
    expect(_textSpanBackgroundTexts(changedText('+$newLine').textSpan!), [
      'VV',
      'YY',
    ]);
    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pumpAndSettle();
    expect(_textSpanBackgroundTexts(changedText(oldLine).textSpan!), [
      'QQ',
      'XX',
    ]);
    expect(_textSpanBackgroundTexts(changedText(newLine).textSpan!), [
      'VV',
      'YY',
    ]);
    expect(tester.takeException(), isNull);
  });

  testWidgets('encoding switch re-decodes cached blobs for diff-only view', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/large.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -1 +1 @@'),
              GitDiffLine.deletion('-garbled old'),
              GitDiffLine.addition('+garbled new'),
            ],
          ),
        ],
      )
      ..diffBlobBytesBySide[(filePath: 'lib/large.dart', oldSide: true)] =
          Uint8List.fromList(<int>[1])
      ..diffBlobBytesBySide[(filePath: 'lib/large.dart', oldSide: false)] =
          Uint8List.fromList(<int>[2]);
    final fileService = _DiffEncodingFileService(
      decode: (bytes, encoding) {
        final oldSide = bytes.single == 1;
        final isBig5 = encoding == native.WorkspaceTextEncoding.big5;
        return native.WorkspaceDecodedText(
          content: isBig5
              ? (oldSide ? '舊內容\n' : '新內容\n')
              : (oldSide ? 'auto old\n' : 'auto new\n'),
          encoding: encoding ?? native.WorkspaceTextEncoding.utf8,
        );
      },
    );

    await _pumpDiffSurface(
      tester,
      backend: backend,
      workspaceFileService: fileService,
    );
    await tester.pumpAndSettle();
    final blobReadsBeforeSwitch = backend.calls
        .where((call) => call.method == 'diffBlobBytes')
        .length;
    expect(find.text('Auto (UTF-8)'), findsOneWidget);

    await tester.tap(find.byTooltip('Switch to Diff Only'));
    await tester.pump();
    expect(find.text('-auto old'), findsOneWidget);
    expect(find.text('+auto new'), findsOneWidget);

    await tester.tap(find.byTooltip('Diff Encoding'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Big5').last);
    await tester.pumpAndSettle();

    expect(find.text('-舊內容'), findsOneWidget);
    expect(find.text('+新內容'), findsOneWidget);
    expect(find.text('Big5'), findsOneWidget);
    expect(
      backend.calls.where((call) => call.method == 'diffBlobBytes').length,
      blobReadsBeforeSwitch,
    );
    expect(fileService.decodeCalls.length, 4);
  });

  testWidgets('encoding switch preserves files hydrated during re-decode', (
    tester,
  ) async {
    final secondBlobGate = Completer<void>();
    final manualDecodeGate = Completer<void>();
    final manualDecodeStarted = Completer<void>();
    final backend = _BlockingDiffBlobBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/first.dart',
            area: .unstaged,
            status: .untracked,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -0,0 +1 @@'),
              GitDiffLine.addition('+garbled first'),
            ],
          ),
          GitDiffFile(
            path: 'lib/second.dart',
            area: .unstaged,
            status: .untracked,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -0,0 +1 @@'),
              GitDiffLine.addition('+garbled second'),
            ],
          ),
        ],
      )
      ..diffBlobBytesBySide[(filePath: 'lib/first.dart', oldSide: false)] =
          Uint8List.fromList(<int>[1])
      ..diffBlobBytesBySide[(filePath: 'lib/second.dart', oldSide: false)] =
          Uint8List.fromList(<int>[2])
      ..gates[(filePath: 'lib/second.dart', oldSide: false)] = secondBlobGate;
    final fileService = _DiffEncodingFileService(
      decode: (bytes, encoding) async {
        final isBig5 = encoding == native.WorkspaceTextEncoding.big5;
        if (isBig5 && bytes.single == 1) {
          if (!manualDecodeStarted.isCompleted) manualDecodeStarted.complete();
          await manualDecodeGate.future;
        }
        return native.WorkspaceDecodedText(
          content: isBig5
              ? (bytes.single == 1 ? '第一個\n' : '第二個\n')
              : (bytes.single == 1 ? 'auto first\n' : 'auto second\n'),
          encoding: encoding ?? native.WorkspaceTextEncoding.utf8,
        );
      },
    );

    await _pumpDiffSurface(
      tester,
      backend: backend,
      workspaceFileService: fileService,
    );
    for (var i = 0; i < 10; i += 1) {
      await tester.pump();
      if (backend.started.contains((
        filePath: 'lib/second.dart',
        oldSide: false,
      ))) {
        break;
      }
    }
    expect(
      backend.started,
      contains((filePath: 'lib/second.dart', oldSide: false)),
    );

    await tester.tap(find.byTooltip('Diff Encoding'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Big5').last);
    for (var i = 0; i < 10 && !manualDecodeStarted.isCompleted; i += 1) {
      await tester.pump();
    }
    expect(manualDecodeStarted.isCompleted, isTrue);

    secondBlobGate.complete();
    for (var i = 0; i < 10; i += 1) {
      await tester.pump();
      if (fileService.decodeCalls.any(
        (call) =>
            call.bytes.single == 2 &&
            call.encoding == native.WorkspaceTextEncoding.big5,
      )) {
        break;
      }
    }
    manualDecodeGate.complete();
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Switch to Diff Only'));
    await tester.pump();
    expect(find.text('+第一個'), findsOneWidget);
    expect(find.text('+第二個'), findsOneWidget);
    expect(find.text('+garbled second'), findsNothing);
  });

  _registerWorkspaceGitDiffSurfaceOpenPathTests();

  testWidgets('diff surface hides zero-valued header stats', (tester) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/added.dart',
            area: .untracked,
            status: .untracked,
            lines: <GitDiffLine>[GitDiffLine.addition('+new')],
            added: 3,
            removed: 0,
          ),
          GitDiffFile(
            path: 'lib/deleted.dart',
            area: .staged,
            status: .deleted,
            lines: <GitDiffLine>[GitDiffLine.deletion('-old')],
            added: 0,
            removed: 2,
          ),
        ],
      );

    await _pumpDiffSurface(tester, backend: backend);
    await tester.pumpAndSettle();

    expect(find.text('+3'), findsOneWidget);
    expect(find.text('-2'), findsOneWidget);
    expect(find.text('+0'), findsNothing);
    expect(find.text('-0'), findsNothing);
  });

  testWidgets('diff surface loads commit diffs from commit payload', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitCommitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/main.dart',
            area: .staged,
            status: .modified,
            lines: <GitDiffLine>[GitDiffLine.addition('+new')],
            sourceLabel: 'Commit',
          ),
        ],
      );

    await _pumpDiffSurface(
      tester,
      backend: backend,
      tab: _diffTab(
        source: .commit,
        filePath: 'packages/app/lib/main.dart',
        title: 'main.dart abc1234',
        scope: .file,
        area: null,
        gitDiffRoot: 'packages/app',
        commitOid: 'abc123456789',
        parentOid: 'def987654321',
        compareRef: 'abc1234',
      ),
    );
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'commitDiff').single.args,
      <String, Object?>{
        'path': p.join('/tmp/project', 'packages', 'app'),
        'commitOid': 'abc123456789',
        'parentOid': 'def987654321',
        'filePath': 'lib/main.dart',
        'oldPath': null,
        'whitespaceMode': GitDiffWhitespaceMode.normal,
      },
    );
    expect(find.text('Commit · lib/main.dart'), findsOneWidget);
    expect(_openFileButton(tester).onPressed, isNull);
  });

  testWidgets('full-file preserves unchanged lines across layouts', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/main.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -3,2 +3,2 @@'),
              GitDiffLine.deletion('-old three'),
              GitDiffLine.addition('+new three'),
              GitDiffLine.context(' line four'),
            ],
            sideBySideRows: <GitDiffSideBySideRow>[
              GitDiffSideBySideRow(kind: .passthrough, lineIndex: 0),
              GitDiffSideBySideRow(
                kind: .pair,
                leftLineIndex: 1,
                leftLineNumber: 33,
                rightLineIndex: 2,
                rightLineNumber: 33,
              ),
              GitDiffSideBySideRow(
                kind: .pair,
                leftLineIndex: 3,
                leftLineNumber: 34,
                rightLineIndex: 3,
                rightLineNumber: 34,
              ),
            ],
            fullFileRows: <GitDiffFullFileRow>[
              // This deliberately incomplete native plan must be rejected,
              // never used to hide unchanged source line two.
              GitDiffFullFileRow(
                kind: .contextRange,
                startIndex: 0,
                endIndex: 1,
              ),
              GitDiffFullFileRow(kind: .line, diffLineIndex: 1, lineNumber: 3),
              GitDiffFullFileRow(
                kind: .line,
                fullLineIndex: 2,
                diffLineIndex: 2,
                lineNumber: 3,
              ),
              GitDiffFullFileRow(
                kind: .line,
                fullLineIndex: 3,
                diffLineIndex: 3,
                lineNumber: 4,
              ),
              GitDiffFullFileRow(kind: .contextRange, startIndex: 4),
            ],
            fullFileSideBySideRows: <GitDiffFullFileSideBySideRow>[
              // This plan also skips source line two; the full-file
              // side-by-side view must recover the missing line.
              GitDiffFullFileSideBySideRow(
                kind: .contextRange,
                oldStartIndex: 0,
                oldEndIndex: 1,
                newStartIndex: 0,
                newEndIndex: 1,
              ),
              GitDiffFullFileSideBySideRow(
                kind: .pair,
                oldStartIndex: 2,
                newStartIndex: 2,
                leftDiffLineIndex: 1,
                rightDiffLineIndex: 2,
              ),
              GitDiffFullFileSideBySideRow(
                kind: .pair,
                oldStartIndex: 3,
                newStartIndex: 3,
                leftDiffLineIndex: 3,
                rightDiffLineIndex: 3,
              ),
              GitDiffFullFileSideBySideRow(
                kind: .contextRange,
                oldStartIndex: 4,
                newStartIndex: 4,
              ),
            ],
            added: 1,
            removed: 1,
          ),
        ],
      )
      ..diffBlobBytesBySide[(
        filePath: 'lib/main.dart',
        oldSide: true,
      )] = Uint8List.fromList(
        'line one\nline two\nold three\nline four\nline five\n'.codeUnits,
      )
      ..diffBlobBytesBySide[(
        filePath: 'lib/main.dart',
        oldSide: false,
      )] = Uint8List.fromList(
        'line one\nline two\nnew three\nline four\nline five\n'.codeUnits,
      );

    await _pumpDiffSurface(tester, backend: backend);
    await tester.pumpAndSettle();

    // Full file + single column (defaults).
    expect(find.byTooltip('Switch to Diff Only'), findsOneWidget);
    expect(find.byTooltip('Switch to Side-by-Side View'), findsOneWidget);
    expect(find.text('line one'), findsOneWidget);
    expect(find.text('line five'), findsOneWidget);
    expect(find.text('old three'), findsOneWidget);
    expect(find.text('line two'), findsOneWidget);
    expect(find.text('new three'), findsOneWidget);
    expect(find.text('Original'), findsNothing);

    // Diff only + single column.
    await tester.tap(find.byTooltip('Switch to Diff Only'));
    await tester.pump();
    expect(find.byTooltip('Switch to Full File View'), findsOneWidget);
    expect(find.byTooltip('Switch to Side-by-Side View'), findsOneWidget);
    expect(find.text('line one'), findsNothing);
    expect(find.text('line five'), findsNothing);
    expect(find.text('-old three'), findsOneWidget);
    expect(find.text('+new three'), findsOneWidget);
    expect(find.text('Original'), findsNothing);

    // Diff only + side-by-side.
    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pump();
    expect(find.byTooltip('Switch to Full File View'), findsOneWidget);
    expect(find.byTooltip('Switch to Single-Column View'), findsOneWidget);
    expect(find.text('Original'), findsOneWidget);
    expect(find.text('Modified'), findsOneWidget);
    expect(find.text('line one'), findsNothing);
    expect(find.text('line five'), findsNothing);
    expect(find.text('old three'), findsOneWidget);
    expect(find.text('new three'), findsOneWidget);

    // Full file + side-by-side.
    // Diff-only retains its valid native side-by-side projection.
    expect(find.text('33'), findsNWidgets(2));

    await tester.tap(find.byTooltip('Switch to Full File View'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Switch to Diff Only'), findsOneWidget);
    expect(find.byTooltip('Switch to Single-Column View'), findsOneWidget);
    expect(find.text('Original'), findsOneWidget);
    expect(find.text('Modified'), findsOneWidget);
    expect(find.text('line one'), findsNWidgets(2));
    expect(find.text('line five'), findsNWidgets(2));
    expect(find.text('line two'), findsNWidgets(2));
    expect(find.text('old three'), findsOneWidget);
    expect(find.text('new three'), findsOneWidget);

    // Full file + single column again.
    await tester.tap(find.byTooltip('Switch to Single-Column View'));
    await tester.pump();
    expect(find.byTooltip('Switch to Diff Only'), findsOneWidget);
    expect(find.byTooltip('Switch to Side-by-Side View'), findsOneWidget);
    expect(find.text('Original'), findsNothing);
    expect(find.text('line one'), findsOneWidget);
    expect(find.text('line five'), findsOneWidget);
    expect(find.text('line two'), findsOneWidget);
  });

  testWidgets('full-file shows distant hunks without losing unchanged ranges', (
    tester,
  ) async {
    const original =
        'start\nkeep two\nold three\nkeep four\nkeep five\nkeep six\n'
        'keep seven\nkeep eight\nold nine\nkeep ten\nkeep eleven\ntail\n';
    const updated =
        'start\nkeep two\nnew three\nkeep four\nkeep five\nkeep six\n'
        'inserted before seven\nkeep seven\nkeep eight\nnew nine\n'
        'keep ten\nkeep eleven\ntail\n';
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/multi.dart',
            area: .staged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -2,3 +2,3 @@'),
              GitDiffLine.context(' keep two'),
              GitDiffLine.deletion('-old three'),
              GitDiffLine.addition('+new three'),
              GitDiffLine.context(' keep four'),
              GitDiffLine.hunk('@@ -7,4 +7,5 @@'),
              GitDiffLine.addition('+inserted before seven'),
              GitDiffLine.context(' keep seven'),
              GitDiffLine.context(' keep eight'),
              GitDiffLine.deletion('-old nine'),
              GitDiffLine.addition('+new nine'),
              GitDiffLine.context(' keep ten'),
            ],
          ),
        ],
      )
      ..diffBlobBytesBySide[(filePath: 'lib/multi.dart', oldSide: true)] =
          Uint8List.fromList(original.codeUnits)
      ..diffBlobBytesBySide[(filePath: 'lib/multi.dart', oldSide: false)] =
          Uint8List.fromList(updated.codeUnits);
    await _pumpDiffSurface(
      tester,
      backend: backend,
      tab: _diffTab(
        filePath: 'lib/multi.dart',
        title: 'multi.dart staged',
        area: .staged,
      ),
    );
    await tester.pumpAndSettle();
    if (const bool.fromEnvironment('ALERA_DIFF_CAPTURE')) {
      await expectLater(
        find.byType(WorkspaceGitDiffSurface),
        matchesGoldenFile('goldens/classic_diff_full_file_unified.png'),
      );
    }

    for (final unchanged in <String>[
      'start',
      'keep five',
      'keep six',
      'keep eleven',
      'tail',
    ]) {
      expect(find.text(unchanged), findsOneWidget, reason: unchanged);
    }
    for (final changed in <String>[
      'old three',
      'new three',
      'inserted before seven',
      'old nine',
      'new nine',
    ]) {
      expect(find.text(changed), findsOneWidget, reason: changed);
    }

    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pumpAndSettle();
    if (const bool.fromEnvironment('ALERA_DIFF_CAPTURE')) {
      await expectLater(
        find.byType(WorkspaceGitDiffSurface),
        matchesGoldenFile('goldens/classic_diff_full_file_side_by_side.png'),
      );
    }
    for (final unchanged in <String>['keep six', 'keep eleven', 'tail']) {
      expect(find.text(unchanged), findsNWidgets(2), reason: unchanged);
    }
    expect(find.text('inserted before seven'), findsOneWidget);

    await tester.tap(find.byTooltip('Switch to Diff Only'));
    await tester.pumpAndSettle();
    if (const bool.fromEnvironment('ALERA_DIFF_CAPTURE')) {
      await expectLater(
        find.byType(WorkspaceGitDiffSurface),
        matchesGoldenFile('goldens/classic_diff_only_side_by_side.png'),
      );
    }
    expect(find.text('tail'), findsNothing);
    expect(find.text('keep six'), findsNothing);
    expect(find.text('old nine'), findsOneWidget);
    expect(find.text('new nine'), findsOneWidget);
  });

  testWidgets(
    'full-file aligns start deletion and EOF insertion without newline',
    (tester) async {
      const original = 'removed at start\nmiddle\nlast';
      const updated = 'middle\nlast\nnew at end';
      final backend = FakeGitBackend()
        ..gitDiffResult = const GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/edge.dart',
              area: .staged,
              status: .modified,
              lines: <GitDiffLine>[
                GitDiffLine.hunk('@@ -1,2 +1 @@'),
                GitDiffLine.deletion('-removed at start'),
                GitDiffLine.context(' middle'),
                GitDiffLine.hunk('@@ -3 +2,2 @@'),
                GitDiffLine.context(' last'),
                GitDiffLine.addition('+new at end'),
              ],
            ),
          ],
        )
        ..diffBlobBytesBySide[(filePath: 'lib/edge.dart', oldSide: true)] =
            Uint8List.fromList(original.codeUnits)
        ..diffBlobBytesBySide[(filePath: 'lib/edge.dart', oldSide: false)] =
            Uint8List.fromList(updated.codeUnits);
      await _pumpDiffSurface(
        tester,
        backend: backend,
        tab: _diffTab(
          filePath: 'lib/edge.dart',
          title: 'edge.dart staged',
          area: .staged,
        ),
      );
      await tester.pumpAndSettle();
      for (final text in <String>[
        'removed at start',
        'middle',
        'last',
        'new at end',
      ]) {
        expect(find.text(text), findsOneWidget, reason: text);
      }

      await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
      await tester.pumpAndSettle();
      expect(find.text('removed at start'), findsOneWidget);
      expect(find.text('new at end'), findsOneWidget);
      expect(find.text('middle'), findsNWidgets(2));
      expect(find.text('last'), findsNWidgets(2));

      await tester.tap(find.byTooltip('Switch to Diff Only'));
      await tester.pumpAndSettle();
      expect(find.text('middle'), findsWidgets);
      expect(find.text('removed at start'), findsOneWidget);
      expect(find.text('new at end'), findsOneWidget);
    },
  );

  testWidgets('full-file handles CRLF blank lines and missing final newline', (
    tester,
  ) async {
    const original = 'head\r\n\r\nmiddle\r\nend';
    const updated = 'head\n\ninserted\nmiddle\nend\n';
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/newlines.dart',
            area: .staged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -1,4 +1,5 @@'),
              GitDiffLine.context(' head'),
              GitDiffLine.context(' '),
              GitDiffLine.addition('+inserted'),
              GitDiffLine.context(' middle'),
              GitDiffLine.context(' end'),
            ],
          ),
        ],
      )
      ..diffBlobBytesBySide[(filePath: 'lib/newlines.dart', oldSide: true)] =
          Uint8List.fromList(original.codeUnits)
      ..diffBlobBytesBySide[(filePath: 'lib/newlines.dart', oldSide: false)] =
          Uint8List.fromList(updated.codeUnits);
    await _pumpDiffSurface(
      tester,
      backend: backend,
      tab: _diffTab(
        filePath: 'lib/newlines.dart',
        title: 'newlines.dart staged',
        area: .staged,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('head'), findsOneWidget);
    expect(find.text('middle'), findsOneWidget);
    expect(find.text('end'), findsOneWidget);
    expect(find.text('inserted'), findsOneWidget);

    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pumpAndSettle();
    expect(find.text('head'), findsNWidgets(2));
    expect(find.text('middle'), findsNWidgets(2));
    expect(find.text('end'), findsNWidgets(2));
    expect(find.text('inserted'), findsOneWidget);
  });

  testWidgets(
    'full-file rejects a structurally complete native plan that hides edits',
    (tester) async {
      final backend = FakeGitBackend()
        ..gitDiffResult = const GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/omitted.dart',
              area: .staged,
              status: .modified,
              lines: <GitDiffLine>[
                GitDiffLine.hunk('@@ -1,3 +1,3 @@'),
                GitDiffLine.context(' before'),
                GitDiffLine.deletion('-old value'),
                GitDiffLine.addition('+new value'),
                GitDiffLine.context(' after'),
              ],
              // These plans cover the entire blob but omit both change rows.
              // Merely checking sequential line indices is not sufficient.
              fullFileRows: <GitDiffFullFileRow>[
                GitDiffFullFileRow(kind: .contextRange, startIndex: 0),
              ],
              fullFileSideBySideRows: <GitDiffFullFileSideBySideRow>[
                GitDiffFullFileSideBySideRow(
                  kind: .contextRange,
                  oldStartIndex: 0,
                  newStartIndex: 0,
                ),
              ],
            ),
          ],
        )
        ..diffBlobBytesBySide[(filePath: 'lib/omitted.dart', oldSide: true)] =
            Uint8List.fromList('before\nold value\nafter\n'.codeUnits)
        ..diffBlobBytesBySide[(filePath: 'lib/omitted.dart', oldSide: false)] =
            Uint8List.fromList('before\nnew value\nafter\n'.codeUnits);
      await _pumpDiffSurface(
        tester,
        backend: backend,
        tab: _diffTab(
          filePath: 'lib/omitted.dart',
          title: 'omitted.dart staged',
          area: .staged,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('old value'), findsOneWidget);
      expect(find.text('new value'), findsOneWidget);
      expect(find.text('before'), findsOneWidget);
      expect(find.text('after'), findsOneWidget);

      await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
      await tester.pumpAndSettle();
      expect(find.text('old value'), findsOneWidget);
      expect(find.text('new value'), findsOneWidget);
      expect(find.text('before'), findsNWidgets(2));
      expect(find.text('after'), findsNWidgets(2));
    },
  );

  testWidgets('full-file still accepts complete native line projection', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/projected.dart',
            area: .staged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -1,3 +1,3 @@'),
              GitDiffLine.context(' before'),
              GitDiffLine.deletion('-old value'),
              GitDiffLine.addition('+new value'),
              GitDiffLine.context(' after'),
            ],
            fullFileRows: <GitDiffFullFileRow>[
              GitDiffFullFileRow(
                kind: .contextRange,
                startIndex: 0,
                endIndex: 1,
              ),
              GitDiffFullFileRow(kind: .line, diffLineIndex: 2, lineNumber: 88),
              GitDiffFullFileRow(
                kind: .line,
                fullLineIndex: 1,
                diffLineIndex: 3,
                lineNumber: 88,
              ),
              GitDiffFullFileRow(
                kind: .contextRange,
                startIndex: 2,
                endIndex: 3,
              ),
            ],
            fullFileSideBySideRows: <GitDiffFullFileSideBySideRow>[
              GitDiffFullFileSideBySideRow(
                kind: .contextRange,
                oldStartIndex: 0,
                oldEndIndex: 1,
                newStartIndex: 0,
                newEndIndex: 1,
              ),
              GitDiffFullFileSideBySideRow(
                kind: .pair,
                oldStartIndex: 1,
                newStartIndex: 1,
                leftDiffLineIndex: 2,
                rightDiffLineIndex: 3,
              ),
              GitDiffFullFileSideBySideRow(
                kind: .contextRange,
                oldStartIndex: 2,
                newStartIndex: 2,
              ),
            ],
          ),
        ],
      )
      ..diffBlobBytesBySide[(filePath: 'lib/projected.dart', oldSide: true)] =
          Uint8List.fromList('before\nold value\nafter\n'.codeUnits)
      ..diffBlobBytesBySide[(filePath: 'lib/projected.dart', oldSide: false)] =
          Uint8List.fromList('before\nnew value\nafter\n'.codeUnits);
    await _pumpDiffSurface(
      tester,
      backend: backend,
      tab: _diffTab(
        filePath: 'lib/projected.dart',
        title: 'projected.dart staged',
        area: .staged,
      ),
    );
    await tester.pumpAndSettle();
    // Artificial 88 distinguishes a native projection from the fallback.
    expect(find.text('88'), findsNWidgets(2));
    expect(find.text('before'), findsOneWidget);
    expect(find.text('after'), findsOneWidget);
    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pumpAndSettle();
    expect(find.text('before'), findsNWidgets(2));
    expect(find.text('after'), findsNWidgets(2));
    expect(find.text('old value'), findsOneWidget);
    expect(find.text('new value'), findsOneWidget);
  });

  testWidgets(
    'full-file read-only paired lines keep matching pixel heights, including blank and inserted lines',
    (tester) async {
      const oldCode =
          'const label = "before";\n\nvoid main() {\n  print(label);\n}\n';
      const newCode =
          'const label = "after";\n\nvoid main() {\n  print(label);\n  print("new");\n}\n';
      final backend = FakeGitBackend()
        ..gitDiffResult = const GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/main.dart',
              area: .staged,
              status: .modified,
              lines: <GitDiffLine>[
                GitDiffLine.hunk('@@ -1,5 +1,6 @@'),
                GitDiffLine.deletion('-const label = "before";'),
                GitDiffLine.addition('+const label = "after";'),
                GitDiffLine.context(' '),
                GitDiffLine.context(' void main() {'),
                GitDiffLine.context('   print(label);'),
                GitDiffLine.addition('+  print("new");'),
                GitDiffLine.context(' }'),
              ],
            ),
          ],
        )
        ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: true)] =
            Uint8List.fromList(oldCode.codeUnits)
        ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
            Uint8List.fromList(newCode.codeUnits);
      await _pumpDiffSurface(
        tester,
        backend: backend,
        tab: _diffTab(
          filePath: 'lib/main.dart',
          title: 'main.dart staged',
          area: .staged,
        ),
      );
      await tester.pumpAndSettle();
      final unifiedHeights = <double>[];
      for (var index = 1; index < 8; index++) {
        final row = find.byKey(ValueKey<String>('git-diff-unified-row-$index'));
        expect(row, findsOneWidget, reason: 'unified row $index');
        unifiedHeights.add(tester.getSize(row).height);
      }
      expect(
        unifiedHeights.every(
          (height) => (height - unifiedHeights.first).abs() < 0.1,
        ),
        isTrue,
        reason: 'full-file unified source lines should have a uniform height',
      );
      await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
      await tester.pumpAndSettle();

      final heights = <double>[];
      for (var index = 2; index < 8; index++) {
        final left = find.byKey(ValueKey<String>('git-diff-left-row-$index'));
        final right = find.byKey(ValueKey<String>('git-diff-right-row-$index'));
        expect(left, findsOneWidget, reason: 'left row $index');
        expect(right, findsOneWidget, reason: 'right row $index');
        final leftHeight = tester.getSize(left).height;
        final rightHeight = tester.getSize(right).height;
        expect(
          leftHeight,
          closeTo(rightHeight, 0.1),
          reason: 'paired row $index',
        );
        heights.add(leftHeight);
      }
      expect(
        heights.every((height) => (height - heights.first).abs() < 0.1),
        isTrue,
        reason: 'full-file source line heights must be stable across syntax, empty lines and gaps',
      );
    },
  );

  testWidgets(
    'diff-only unified and side-by-side rows retain consistent pixel heights',
    (tester) async {
      final backend = FakeGitBackend()
        ..gitDiffResult = const GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/main.dart',
              area: .staged,
              status: .modified,
              lines: <GitDiffLine>[
                GitDiffLine.hunk('@@ -1,8 +1,8 @@'),
                GitDiffLine.context(' const label = "unchanged";'),
                GitDiffLine.deletion('-const oldValue = 123;'),
                GitDiffLine.addition('+const newValue = 129;'),
                GitDiffLine.context(' '),
                GitDiffLine.deletion('-'),
                GitDiffLine.addition('+'),
                GitDiffLine.context(' void main() {}'),
                GitDiffLine.context(' // next'),
                GitDiffLine.hunk('@@ -32,3 +32,4 @@'),
                GitDiffLine.context(' void second() {}'),
                GitDiffLine.addition('+  print("new");'),
                GitDiffLine.context(' }'),
              ],
            ),
          ],
        );
      await _pumpDiffSurface(
        tester,
        backend: backend,
        tab: _diffTab(
          filePath: 'lib/main.dart',
          title: 'main.dart staged',
          area: .staged,
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Switch to Diff Only'));
      await tester.pumpAndSettle();

      final unifiedHeights = <double>[];
      for (var index = 1; index <= 8; index++) {
        final row = find.byKey(ValueKey<String>('git-diff-unified-row-$index'));
        expect(row, findsOneWidget);
        unifiedHeights.add(tester.getSize(row).height);
      }
      expect(
        unifiedHeights.every(
          (height) => (height - unifiedHeights.first).abs() < .1,
        ),
        isTrue,
        reason:
            'diff-only hunk, context, empty, insertion and deletion rows must share a stable height: $unifiedHeights',
      );

      await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
      await tester.pumpAndSettle();
      final pairedHeights = <double>[];
      for (var index = 2; index <= 9; index++) {
        final left = find.byKey(ValueKey<String>('git-diff-left-row-$index'));
        final right = find.byKey(ValueKey<String>('git-diff-right-row-$index'));
        expect(left, findsOneWidget);
        expect(right, findsOneWidget);
        final leftHeight = tester.getSize(left).height;
        final rightHeight = tester.getSize(right).height;
        expect(
          leftHeight,
          closeTo(rightHeight, .1),
          reason: 'diff-only side-by-side row $index',
        );
        pairedHeights.add(leftHeight);
      }
      expect(
        pairedHeights.every(
          (height) => (height - pairedHeights.first).abs() < .1,
        ),
        isTrue,
        reason:
            'diff-only hunk and side cells must share a stable height: $pairedHeights',
      );
    },
  );

  testWidgets(
    'diff-only native projected rows align both pane heights and vertical scroll',
    (tester) async {
      final lines = <GitDiffLine>[
        const GitDiffLine.hunk('@@ -1,75 +1,76 @@'),
        const GitDiffLine.deletion('-old first'),
        const GitDiffLine.addition('+new first'),
        const GitDiffLine.addition('+extra added'),
        for (var index = 0; index < 72; index++)
          GitDiffLine.context(' keep $index'),
        const GitDiffLine.hunk('@@ -75 +76 @@'),
        const GitDiffLine.deletion('-old last'),
        const GitDiffLine.addition('+new last'),
      ];
      final projectedRows = <GitDiffSideBySideRow>[
        const GitDiffSideBySideRow(kind: .passthrough, lineIndex: 0),
        const GitDiffSideBySideRow(
          kind: .pair,
          leftLineIndex: 1,
          rightLineIndex: 2,
          leftLineNumber: 1,
          rightLineNumber: 1,
        ),
        const GitDiffSideBySideRow(
          kind: .pair,
          rightLineIndex: 3,
          rightLineNumber: 2,
        ),
        for (var index = 0; index < 72; index++)
          GitDiffSideBySideRow(
            kind: .pair,
            leftLineIndex: 4 + index,
            rightLineIndex: 4 + index,
            leftLineNumber: 2 + index,
            rightLineNumber: 3 + index,
          ),
        const GitDiffSideBySideRow(kind: .passthrough, lineIndex: 76),
        const GitDiffSideBySideRow(
          kind: .pair,
          leftLineIndex: 77,
          rightLineIndex: 78,
          leftLineNumber: 75,
          rightLineNumber: 76,
        ),
      ];
      final backend = FakeGitBackend()
        ..gitDiffResult = GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/projected.dart',
              area: .staged,
              status: .modified,
              lines: lines,
              sideBySideRows: projectedRows,
              oldPath: 'old/path/to/projected.dart',
            ),
          ],
        );
      await _pumpDiffSurface(
        tester,
        backend: backend,
        tab: _diffTab(
          filePath: 'lib/projected.dart',
          title: 'projected.dart staged',
          area: .staged,
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Switch to Diff Only'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
      await tester.pumpAndSettle();

      final leftList = tester.widget<ListView>(
        find.byKey(const ValueKey<String>('git-diff-side-by-side-left-list')),
      );
      final rightList = tester.widget<ListView>(
        find.byKey(const ValueKey<String>('git-diff-side-by-side-right-list')),
      );
      final leftScroll = leftList.controller!;
      final rightScroll = rightList.controller!;
      // The first-change navigator scrolls to its hunk by default. Return to
      // the top before measuring the lazily instantiated file/header rows.
      leftScroll.jumpTo(0);
      await tester.pump();
      for (var index = 0; index <= 10; index++) {
        final left = find.byKey(ValueKey<String>('git-diff-left-row-$index'));
        final right = find.byKey(ValueKey<String>('git-diff-right-row-$index'));
        expect(left, findsOneWidget);
        expect(right, findsOneWidget);
        expect(
          tester.getSize(left).height,
          closeTo(tester.getSize(right).height, .1),
          reason: 'native projected row $index (including unmatched insertion)',
        );
      }
      expect(leftScroll.position.maxScrollExtent, greaterThan(0));
      expect(
        leftScroll.position.maxScrollExtent,
        closeTo(rightScroll.position.maxScrollExtent, .5),
        reason: 'both projected panes must have identical total visual height',
      );
      leftScroll.jumpTo(leftScroll.position.maxScrollExtent * .65);
      await tester.pump();
      expect(rightScroll.offset, closeTo(leftScroll.offset, .5));
      rightScroll.jumpTo(rightScroll.position.maxScrollExtent * .95);
      await tester.pump();
      expect(leftScroll.offset, closeTo(rightScroll.offset, .5));
    },
  );

  testWidgets(
    'diff-only working tree stays read-only after editable full-file',
    (tester) async {
      const oldCode = 'const count = 1;\n';
      const newCode = 'const count = 2;\n';
      final backend = FakeGitBackend()
        ..gitDiffResult = const GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/main.dart',
              area: .unstaged,
              status: .modified,
              lines: <GitDiffLine>[
                GitDiffLine.hunk('@@ -1 +1 @@'),
                GitDiffLine.deletion('-const count = 1;'),
                GitDiffLine.addition('+const count = 2;'),
              ],
            ),
          ],
        )
        ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: true)] =
            Uint8List.fromList(oldCode.codeUnits)
        ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
            Uint8List.fromList(newCode.codeUnits);
      final files = _EditableDiffFileService(content: newCode);
      await _pumpDiffSurface(
        tester,
        backend: backend,
        workspaceFileService: files,
        tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
      await tester.pumpAndSettle();
      final editor = find.byKey(
        const ValueKey<String>('git-diff-working-tree-editor-lib/main.dart'),
      );
      expect(editor, findsOneWidget);
      await tester.tap(find.byTooltip('Switch to Diff Only'));
      await tester.pumpAndSettle();
      expect(editor, findsNothing);
      expect(find.text('Original'), findsOneWidget);
      expect(find.text('Modified'), findsOneWidget);
      expect(find.text('const count = 1;'), findsOneWidget);
      expect(find.text('const count = 2;'), findsOneWidget);
      expect(files.writes, isEmpty);
    },
  );

  testWidgets('oversized tracked full-file preview falls back to diff only', (
    tester,
  ) async {
    final oversized = Uint8List(2 * 1024 * 1024 + 1);
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/huge.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -1 +1 @@'),
              GitDiffLine.deletion('-old value'),
              GitDiffLine.addition('+new value'),
            ],
          ),
        ],
      )
      ..diffBlobBytesBySide[(filePath: 'lib/huge.dart', oldSide: true)] =
          oversized
      ..diffBlobBytesBySide[(filePath: 'lib/huge.dart', oldSide: false)] =
          oversized;
    final fileService = _DiffEncodingFileService();

    await _pumpDiffSurface(
      tester,
      backend: backend,
      workspaceFileService: fileService,
      tab: _diffTab(filePath: 'lib/huge.dart', title: 'huge.dart unstaged'),
    );
    await tester.pumpAndSettle();

    expect(
      find.text(
        'Full file preview is limited for large files. Showing diff only.',
      ),
      findsOneWidget,
    );
    expect(find.text('-old value'), findsOneWidget);
    expect(find.text('+new value'), findsOneWidget);
    expect(fileService.decodeCalls, isEmpty);
    expect(
      find.byKey(
        const ValueKey<String>('git-diff-working-tree-editor-lib/huge.dart'),
      ),
      findsNothing,
    );
  });

  testWidgets('whitespace comparison selection is sticky and reloads diff', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/main.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.deletion('-old'),
              GitDiffLine.addition('+new'),
            ],
          ),
        ],
      );
    final controller = _GitDiffSurfaceTestController();

    await _pumpDiffSurface(
      tester,
      backend: backend,
      controller: controller,
      tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
    );
    await tester.pumpAndSettle();

    expect(find.text('Normal'), findsOneWidget);
    await tester.tap(find.byTooltip('Whitespace Comparison'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Ignore Whitespace Changes').last);
    await tester.pumpAndSettle();

    expect(
      controller.state.viewPrefs.gitDiffWhitespaceMode,
      GitDiffWhitespaceMode.ignoreChanges.name,
    );
    expect(
      backend.calls
          .where((call) => call.method == 'diff')
          .last
          .args['whitespaceMode'],
      GitDiffWhitespaceMode.ignoreChanges,
    );
    expect(find.text('Ignore Whitespace Changes'), findsOneWidget);
  });

  testWidgets('new diff surface reuses persisted whitespace comparison mode', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/main.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[GitDiffLine.addition('+new')],
          ),
        ],
      );
    final controller = _GitDiffSurfaceTestController(
      initialViewPrefs: WorkbenchViewPrefs.defaults.copyWith(
        gitDiffWhitespaceMode: GitDiffWhitespaceMode.ignoreAll.name,
      ),
    );

    await _pumpDiffSurface(
      tester,
      backend: backend,
      controller: controller,
      tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
    );
    await tester.pumpAndSettle();

    expect(find.text('Ignore All Whitespace'), findsOneWidget);
    expect(
      backend.calls
          .where((call) => call.method == 'diff')
          .single
          .args['whitespaceMode'],
      GitDiffWhitespaceMode.ignoreAll,
    );

    controller.setGitDiffWhitespaceMode(GitDiffWhitespaceMode.ignoreEol.name);
    await tester.pumpAndSettle();

    expect(find.text('Ignore End-of-Line Whitespace'), findsOneWidget);
    expect(
      backend.calls
          .where((call) => call.method == 'diff')
          .last
          .args['whitespaceMode'],
      GitDiffWhitespaceMode.ignoreEol,
    );
  });

  testWidgets('working-tree side-by-side right pane edits and saves file', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    String? clipboardText;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          clipboardText =
              (call.arguments as Map<Object?, Object?>)['text'] as String?;
        }
        if (call.method == 'Clipboard.getData') {
          return <String, Object?>{'text': clipboardText};
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/main.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -1,1 +1,1 @@'),
              GitDiffLine.deletion('-old line'),
              GitDiffLine.addition('+new line'),
            ],
          ),
        ],
      )
      ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: true)] =
          Uint8List.fromList('old line\n'.codeUnits)
      ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
          Uint8List.fromList('new line\n'.codeUnits);
    final files = _EditableDiffFileService(content: 'new line\n');

    await _pumpDiffSurface(
      tester,
      backend: backend,
      workspaceFileService: files,
      tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pumpAndSettle();

    final editor = find.byKey(
      const ValueKey<String>('git-diff-working-tree-editor-lib/main.dart'),
    );
    final original = find.byKey(
      const ValueKey<String>('git-diff-working-tree-original-lib/main.dart'),
    );
    expect(editor, findsOneWidget);
    expect(original, findsOneWidget);
    final originalEditor = tester.widget<TextField>(original);
    final workspaceEditor = tester.widget<TextField>(editor);
    expect(originalEditor.readOnly, isTrue);
    expect(workspaceEditor.readOnly, isFalse);
    expect(find.text('Workspace · Editable'), findsOneWidget);
    expect(tester.getSize(editor).height, greaterThan(400));
    expect(originalEditor.controller!.text, 'old line\n');
    expect(workspaceEditor.controller!.text, 'new line\n');

    final originalController = originalEditor.controller!;
    originalEditor.focusNode!.requestFocus();
    originalController.selection = const TextSelection(
      baseOffset: 0,
      extentOffset: 8,
    );
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    expect(clipboardText, 'old line');

    await tester.enterText(editor, 'edited line\n');
    await tester.pump();
    expect(find.text('+1'), findsWidgets);
    expect(find.text('-1'), findsWidgets);

    await tester.tap(find.byTooltip('Save File'));
    await tester.pumpAndSettle();

    expect(files.writes, hasLength(1));
    expect(files.writes.single.currentDisplayContent, 'edited line\n');
    expect(files.writes.single.expectedContentToken, 'token-1');
    expect(files.writes.single.overwriteIfChanged, isFalse);
    expect(files.writes.single.encoding, native.WorkspaceTextEncoding.utf8);
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('editable side-by-side syntax highlights both panes', (
    tester,
  ) async {
    const oldCode = 'const int oldValue = 1;\n';
    const newCode = 'const int newValue = 2;\n';
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/main.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -1,1 +1,1 @@'),
              GitDiffLine.deletion('-const int oldValue = 1;'),
              GitDiffLine.addition('+const int newValue = 2;'),
            ],
          ),
        ],
      )
      ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: true)] =
          Uint8List.fromList(oldCode.codeUnits)
      ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
          Uint8List.fromList(newCode.codeUnits);
    final files = _EditableDiffFileService(content: newCode);

    await _pumpDiffSurface(
      tester,
      backend: backend,
      workspaceFileService: files,
      tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pumpAndSettle();

    final original = find.byKey(
      const ValueKey<String>('git-diff-working-tree-original-lib/main.dart'),
    );
    final editor = find.byKey(
      const ValueKey<String>('git-diff-working-tree-editor-lib/main.dart'),
    );
    final originalField = tester.widget<TextField>(original);
    final editorField = tester.widget<TextField>(editor);
    final originalSpan = originalField.controller!.buildTextSpan(
      context: tester.element(original),
      style: originalField.style,
      withComposing: false,
    );
    final editorSpan = editorField.controller!.buildTextSpan(
      context: tester.element(editor),
      style: editorField.style,
      withComposing: false,
    );
    expect(_textSpanColors(originalSpan).length, greaterThan(1));
    expect(_textSpanColors(editorSpan).length, greaterThan(1));
  });

  testWidgets(
    'editable side-by-side highlights changed characters as text changes',
    (tester) async {
      const oldCode = 'const value = 12345;\n';
      const newCode = 'const value = 12945;\n';
      final backend = FakeGitBackend()
        ..gitDiffResult = const GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/main.dart',
              area: .unstaged,
              status: .modified,
              lines: <GitDiffLine>[
                GitDiffLine.hunk('@@ -1,1 +1,1 @@'),
                GitDiffLine.deletion('-const value = 12345;'),
                GitDiffLine.addition('+const value = 12945;'),
              ],
            ),
          ],
        )
        ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: true)] =
            Uint8List.fromList(oldCode.codeUnits)
        ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
            Uint8List.fromList(newCode.codeUnits);

      await _pumpDiffSurface(
        tester,
        backend: backend,
        workspaceFileService: _EditableDiffFileService(content: newCode),
        tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
      await tester.pumpAndSettle();

      final original = find.byKey(
        const ValueKey<String>('git-diff-working-tree-original-lib/main.dart'),
      );
      final editor = find.byKey(
        const ValueKey<String>('git-diff-working-tree-editor-lib/main.dart'),
      );

      TextSpan displayedSpan(Finder finder) {
        final field = tester.widget<TextField>(finder);
        return field.controller!.buildTextSpan(
          context: tester.element(finder),
          style: field.style,
          withComposing: false,
        );
      }

      expect(_textSpanBackgroundTexts(displayedSpan(original)), <String>['3']);
      expect(_textSpanBackgroundTexts(displayedSpan(editor)), <String>['9']);
      expect(
        _textSpanBackgroundColors(displayedSpan(original)),
        contains(AleraTokens.error.withValues(alpha: 0.45)),
      );
      expect(
        _textSpanBackgroundColors(displayedSpan(editor)),
        contains(AleraTokens.success.withValues(alpha: 0.45)),
      );

      await tester.enterText(editor, oldCode);
      await tester.pumpAndSettle();
      expect(_textSpanBackgroundTexts(displayedSpan(original)), isEmpty);
      expect(_textSpanBackgroundTexts(displayedSpan(editor)), isEmpty);

      await tester.enterText(editor, newCode);
      await tester.pumpAndSettle();
      expect(_textSpanBackgroundTexts(displayedSpan(editor)), <String>['9']);
    },
  );

  testWidgets('editable side-by-side shows x scrollbars and syncs x/y scroll', (
    tester,
  ) async {
    final longLine = List<String>.filled(180, 'x').join();
    final oldContent = List<String>.generate(
      80,
      (index) => 'old $index $longLine',
    ).join('\n');
    final newContent = List<String>.generate(
      80,
      (index) => 'new $index $longLine',
    ).join('\n');
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/main.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -1,1 +1,1 @@'),
              GitDiffLine.deletion('-old line'),
              GitDiffLine.addition('+new line'),
            ],
          ),
        ],
      )
      ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: true)] =
          Uint8List.fromList('$oldContent\n'.codeUnits)
      ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
          Uint8List.fromList('$newContent\n'.codeUnits);
    final files = _EditableDiffFileService(content: '$newContent\n');

    await _pumpDiffSurface(
      tester,
      backend: backend,
      workspaceFileService: files,
      tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pumpAndSettle();

    final leftXFinder = find.byKey(
      const ValueKey<String>(
        'git-diff-working-tree-original-x-scrollbar-lib/main.dart',
      ),
    );
    final rightXFinder = find.byKey(
      const ValueKey<String>(
        'git-diff-working-tree-editor-x-scrollbar-lib/main.dart',
      ),
    );
    final leftYFinder = find.byKey(
      const ValueKey<String>(
        'git-diff-working-tree-original-y-scrollbar-lib/main.dart',
      ),
    );
    final rightYFinder = find.byKey(
      const ValueKey<String>(
        'git-diff-working-tree-editor-y-scrollbar-lib/main.dart',
      ),
    );
    final overviewFinder = find.byKey(
      const ValueKey<String>('git-diff-working-tree-overview-lib/main.dart'),
    );

    expect(leftXFinder, findsOneWidget);
    expect(rightXFinder, findsOneWidget);
    expect(leftYFinder, findsOneWidget);
    expect(rightYFinder, findsOneWidget);
    expect(overviewFinder, findsOneWidget);
    expect(find.byTooltip('Diff Overview'), findsOneWidget);

    final leftX = tester.widget<Scrollbar>(leftXFinder).controller!;
    final rightX = tester.widget<Scrollbar>(rightXFinder).controller!;
    final leftY = tester.widget<Scrollbar>(leftYFinder).controller!;
    final rightY = tester.widget<Scrollbar>(rightYFinder).controller!;

    expect(tester.widget<Scrollbar>(leftXFinder).thumbVisibility, isTrue);
    expect(tester.widget<Scrollbar>(rightXFinder).thumbVisibility, isTrue);

    leftX.jumpTo(120);
    await tester.pump();
    expect(rightX.offset, closeTo(leftX.offset, 0.5));

    leftY.jumpTo(180);
    await tester.pump();
    expect(rightY.offset, closeTo(leftY.offset, 0.5));

    rightY.jumpTo(0);
    await tester.pump();
    final overviewTopLeft = tester.getTopLeft(overviewFinder);
    final overviewSize = tester.getSize(overviewFinder);
    await tester.tapAt(
      overviewTopLeft +
          Offset(overviewSize.width / 2, overviewSize.height * 0.75),
    );
    await tester.pump();
    expect(rightY.offset, greaterThan(0));
    expect(leftY.offset, closeTo(rightY.offset, 0.5));
  });

  testWidgets('single-column diff shows interactive overview ruler', (
    tester,
  ) async {
    String? copiedText;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copiedText =
              (call.arguments as Map<Object?, Object?>)['text'] as String?;
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    final lines = <GitDiffLine>[
      const GitDiffLine.hunk('@@ -1,80 +1,80 @@'),
      for (var index = 0; index < 80; index += 1)
        if (index == 10)
          const GitDiffLine.deletion('-old changed')
        else if (index == 11)
          const GitDiffLine.addition('+new changed')
        else
          GitDiffLine.context(' line $index'),
    ];
    final backend = FakeGitBackend()
      ..gitDiffResult = GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/main.dart',
            area: .unstaged,
            status: .modified,
            lines: lines,
          ),
        ],
      );

    await _pumpDiffSurface(
      tester,
      backend: backend,
      tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Switch to Diff Only'));
    await tester.pumpAndSettle();

    final listFinder = find.byKey(
      const ValueKey<String>('git-diff-single-column-list'),
    );
    final overviewFinder = find.byKey(
      const ValueKey<String>('git-diff-single-column-overview'),
    );
    expect(listFinder, findsOneWidget);
    expect(overviewFinder, findsOneWidget);
    expect(find.byTooltip('Diff Overview'), findsOneWidget);
    expect(find.byType(SelectionArea), findsOneWidget);

    await tester.tap(find.text('+new changed'));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    expect(copiedText, isNotNull);
    expect(copiedText, contains('+new changed'));

    final list = tester.widget<ListView>(listFinder);
    final controller = list.controller!;
    expect(controller.hasClients, isTrue);
    expect(controller.position.maxScrollExtent, greaterThan(0));

    controller.jumpTo(0);
    await tester.pump();
    final overviewTopLeft = tester.getTopLeft(overviewFinder);
    final overviewSize = tester.getSize(overviewFinder);
    await tester.tapAt(
      overviewTopLeft +
          Offset(overviewSize.width / 2, overviewSize.height * 0.8),
    );
    await tester.pump();
    expect(controller.offset, greaterThan(0));
  });

  testWidgets('diff-only side-by-side selection stays in the active pane', (
    tester,
  ) async {
    String? copiedText;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copiedText =
              (call.arguments as Map<Object?, Object?>)['text'] as String?;
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/main.dart',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -1,2 +1,2 @@'),
              GitDiffLine.deletion('-left one'),
              GitDiffLine.addition('+right one'),
              GitDiffLine.deletion('-left two'),
              GitDiffLine.addition('+right two'),
            ],
          ),
        ],
      );

    await _pumpDiffSurface(
      tester,
      backend: backend,
      tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Switch to Diff Only'));
    await tester.pump();
    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pump();

    await tester.tap(find.text('right one'));
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();

    expect(copiedText, isNotNull);
    expect(copiedText, contains('right one'));
    expect(copiedText, contains('right two'));
    expect(copiedText, isNot(contains('left one')));
    expect(copiedText, isNot(contains('left two')));
  });

  testWidgets(
    'read-only diff keeps horizontal scrolling in all content and layout modes',
    (tester) async {
      final longLine = List<String>.filled(320, 'x').join();
      final backend = FakeGitBackend()
        ..gitDiffResult = GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/main.dart',
              area: .staged,
              status: .modified,
              lines: <GitDiffLine>[
                const GitDiffLine.hunk('@@ -1,1 +1,1 @@'),
                const GitDiffLine.deletion('-old line'),
                GitDiffLine.addition('+$longLine'),
              ],
            ),
          ],
        )
        ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: true)] =
            Uint8List.fromList('old line\n'.codeUnits)
        ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
            Uint8List.fromList('$longLine\n'.codeUnits);

      await _pumpDiffSurface(
        tester,
        backend: backend,
        tab: _diffTab(
          filePath: 'lib/main.dart',
          title: 'main.dart staged',
          area: .staged,
        ),
      );
      await tester.pumpAndSettle();

      Future<ScrollController> expectHorizontalScroll(String key) async {
        final finder = find.byKey(ValueKey<String>(key));
        expect(finder, findsOneWidget);
        final controller = tester.widget<Scrollbar>(finder).controller!;
        expect(controller.hasClients, isTrue);
        expect(controller.position.maxScrollExtent, greaterThan(0));
        controller.jumpTo(controller.position.maxScrollExtent);
        await tester.pump();
        expect(controller.offset, greaterThan(0));
        return controller;
      }

      // Full file + single column.
      await expectHorizontalScroll('git-diff-single-column-x-scrollbar');

      // Diff only + single column.
      await tester.tap(find.byTooltip('Switch to Diff Only'));
      await tester.pumpAndSettle();
      await expectHorizontalScroll('git-diff-single-column-x-scrollbar');

      // Diff only + side-by-side.
      await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
      await tester.pumpAndSettle();
      final leftX = await expectHorizontalScroll(
        'git-diff-side-by-side-left-x-scrollbar',
      );
      final rightXFinder = find.byKey(
        const ValueKey<String>('git-diff-side-by-side-right-x-scrollbar'),
      );
      expect(rightXFinder, findsOneWidget);
      final rightX = tester.widget<Scrollbar>(rightXFinder).controller!;
      expect(rightX.offset, closeTo(leftX.offset, 0.5));

      final leftYFinder = find.byKey(
        const ValueKey<String>('git-diff-side-by-side-left-y-scrollbar'),
      );
      final rightYFinder = find.byKey(
        const ValueKey<String>('git-diff-side-by-side-right-y-scrollbar'),
      );
      final leftY = tester.widget<Scrollbar>(leftYFinder).controller!;
      final rightY = tester.widget<Scrollbar>(rightYFinder).controller!;
      if (leftY.position.maxScrollExtent > 0) {
        leftY.jumpTo(leftY.position.maxScrollExtent);
        await tester.pump();
        expect(rightY.offset, closeTo(leftY.offset, 0.5));
      }

      // Full file + side-by-side.
      await tester.tap(find.byTooltip('Switch to Full File View'));
      await tester.pumpAndSettle();
      final fullLeftX = await expectHorizontalScroll(
        'git-diff-side-by-side-left-x-scrollbar',
      );
      final fullRightX = tester
          .widget<Scrollbar>(
            find.byKey(
              const ValueKey<String>('git-diff-side-by-side-right-x-scrollbar'),
            ),
          )
          .controller!;
      expect(fullRightX.offset, closeTo(fullLeftX.offset, 0.5));
    },
  );

  testWidgets(
    'editable side-by-side selection keeps manual horizontal scroll position',
    (tester) async {
      final longLine = List<String>.filled(220, 'x').join();
      final content = '$longLine\nshort\n';
      final backend = FakeGitBackend()
        ..gitDiffResult = const GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/main.dart',
              area: .unstaged,
              status: .modified,
              lines: <GitDiffLine>[
                GitDiffLine.hunk('@@ -1,1 +1,1 @@'),
                GitDiffLine.deletion('-old line'),
                GitDiffLine.addition('+new line'),
              ],
            ),
          ],
        )
        ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: true)] =
            Uint8List.fromList(content.codeUnits)
        ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
            Uint8List.fromList(content.codeUnits);
      final files = _EditableDiffFileService(content: content);

      await _pumpDiffSurface(
        tester,
        backend: backend,
        workspaceFileService: files,
        tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
      await tester.pumpAndSettle();

      final editorFinder = find.byKey(
        const ValueKey<String>('git-diff-working-tree-editor-lib/main.dart'),
      );
      final rightXFinder = find.byKey(
        const ValueKey<String>(
          'git-diff-working-tree-editor-x-scrollbar-lib/main.dart',
        ),
      );
      final editor = tester.widget<TextField>(editorFinder);
      final controller = editor.controller!;
      final rightX = tester.widget<Scrollbar>(rightXFinder).controller!;

      editor.focusNode!.requestFocus();
      await tester.pump();
      expect(editor.focusNode!.hasFocus, isTrue);
      rightX.jumpTo(180);
      await tester.pump();
      expect(rightX.offset, closeTo(180, 0.5));

      controller.selection = TextSelection.collapsed(offset: longLine.length);
      await tester.pumpAndSettle();
      expect(rightX.offset, closeTo(180, 0.5));

      controller.selection = TextSelection.collapsed(
        offset: longLine.length + 1 + 'short'.length,
      );
      await tester.pumpAndSettle();
      expect(rightX.offset, closeTo(180, 0.5));
    },
  );

  test('editable side-by-side alignment inserts visual spacers only', () {
    final insertion = workspaceEditableDiffAlignmentForTesting(
      baseline: 'first\nlast\n',
      current: 'first\ninserted one\ninserted two\nlast\n',
    );
    expect(insertion.oldSpacers, <({int afterLine, int count})>[
      (afterLine: 0, count: 2),
    ]);
    expect(insertion.newSpacers, isEmpty);
    expect(insertion.added, 2);
    expect(insertion.removed, 0);

    final deletion = workspaceEditableDiffAlignmentForTesting(
      baseline: 'first\nremoved one\nremoved two\nlast\n',
      current: 'first\nlast\n',
    );
    expect(deletion.oldSpacers, isEmpty);
    expect(deletion.newSpacers, <({int afterLine, int count})>[
      (afterLine: 0, count: 2),
    ]);
    expect(deletion.added, 0);
    expect(deletion.removed, 2);
  });

  testWidgets('staged side-by-side diff stays read only', (tester) async {
    const oldCode = 'const int oldValue = 1;\n';
    const stagedCode = 'const int stagedValue = 2;\n';
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'lib/main.dart',
            area: .staged,
            status: .modified,
            lines: <GitDiffLine>[
              GitDiffLine.hunk('@@ -1,1 +1,1 @@'),
              GitDiffLine.deletion('-const int oldValue = 1;'),
              GitDiffLine.addition('+const int stagedValue = 2;'),
            ],
          ),
        ],
      )
      ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: true)] =
          Uint8List.fromList(oldCode.codeUnits)
      ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
          Uint8List.fromList(stagedCode.codeUnits);
    final files = _EditableDiffFileService(content: 'workspace line\n');

    await _pumpDiffSurface(
      tester,
      backend: backend,
      workspaceFileService: files,
      tab: _diffTab(
        filePath: 'lib/main.dart',
        title: 'main.dart staged',
        area: .staged,
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
    await tester.pumpAndSettle();

    expect(
      find.byKey(
        const ValueKey<String>('git-diff-working-tree-editor-lib/main.dart'),
      ),
      findsNothing,
    );
    expect(find.byType(SelectionArea), findsNWidgets(2));
    expect(files.readCount, 0);
    expect(find.text('Modified'), findsOneWidget);
    for (final code in <String>[
      'const int oldValue = 1;',
      'const int stagedValue = 2;',
    ]) {
      final textFinder = find.byWidgetPredicate(
        (widget) => widget is Text && widget.textSpan?.toPlainText() == code,
      );
      expect(textFinder, findsOneWidget);
      final text = tester.widget<Text>(textFinder);
      expect(_textSpanColors(text.textSpan!).length, greaterThan(1));
    }
  });

  // Unlike the normal widget tests, this group uses the real Rust-backed
  // CodeForge editor. The normal tests cover TextField fallback only because
  // the generated Rope FFI is not initialized in flutter_test by default.
  final nativeDiffDll = Platform.environment['ALERA_CODE_FORGE_TEST_DLL'];
  final hasNativeDiffDll =
      Platform.isWindows &&
      nativeDiffDll != null &&
      File(nativeDiffDll).existsSync();
  group('editable full-file native CodeForge alignment', () {
    setUpAll(() async {
      if (!hasNativeDiffDll) return;
      await code_forge_rust.RustLib.init(
        externalLibrary: ExternalLibrary.open(nativeDiffDll),
      );
    });

    testWidgets(
      'editable panes align scroll ranges after inserted and removed lines',
      (tester) async {
        final oldLines = List<String>.generate(100, (index) => 'line $index');
        final newLines = List<String>.from(oldLines)
          ..insertAll(20, <String>['insert one', 'insert two', 'insert three'])
          ..removeRange(61, 63);
        final oldCode = '${oldLines.join('\n')}\n';
        final newCode = '${newLines.join('\n')}\n';
        final backend = FakeGitBackend()
          ..gitDiffResult = const GitDiffResult(
            files: <GitDiffFile>[
              GitDiffFile(
                path: 'lib/main.dart',
                area: .unstaged,
                status: .modified,
                lines: <GitDiffLine>[
                  GitDiffLine.hunk('@@ -1,1 +1,1 @@'),
                  GitDiffLine.deletion('-line 0'),
                  GitDiffLine.addition('+line 0'),
                ],
              ),
            ],
          )
          ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: true)] =
              Uint8List.fromList(oldCode.codeUnits)
          ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
              Uint8List.fromList(newCode.codeUnits);
        await _pumpDiffSurface(
          tester,
          backend: backend,
          workspaceFileService: _EditableDiffFileService(content: newCode),
          tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
        );
        await tester.pumpAndSettle();
        await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
        // CodeForge has a perpetual caret animation; it never settles.
        for (var frame = 0; frame < 12; frame++) {
          await tester.pump(const Duration(milliseconds: 100));
        }

        expect(find.byType(code_forge.CodeForge), findsNWidgets(2));
        final left = tester.widget<code_forge.CodeForge>(
          find.byKey(
            const ValueKey<String>(
              'git-diff-working-tree-original-lib/main.dart',
            ),
          ),
        );
        final right = tester.widget<code_forge.CodeForge>(
          find.byKey(
            const ValueKey<String>(
              'git-diff-working-tree-editor-lib/main.dart',
            ),
          ),
        );
        expect(left.controller!.virtualRemovedBlocks, isNotEmpty);
        expect(right.controller!.virtualRemovedBlocks, isNotEmpty);
        final leftTotalLines =
            left.controller!.lineCount +
            left.controller!.virtualRemovedBlocks.fold<int>(
              0,
              (total, block) => total + block.lineCount,
            );
        final rightTotalLines =
            right.controller!.lineCount +
            right.controller!.virtualRemovedBlocks.fold<int>(
              0,
              (total, block) => total + block.lineCount,
            );
        expect(
          leftTotalLines,
          rightTotalLines,
          reason:
              'CodeForge logical visual counts: left actual ${left.controller!.lineCount}, right actual ${right.controller!.lineCount}, left virtual ${left.controller!.virtualRemovedBlocks.map((block) => block.lineCount).toList()}, right virtual ${right.controller!.virtualRemovedBlocks.map((block) => block.lineCount).toList()}',
        );

        final leftY = tester
            .widget<Scrollbar>(
              find.byKey(
                const ValueKey<String>(
                  'git-diff-working-tree-original-y-scrollbar-lib/main.dart',
                ),
              ),
            )
            .controller!;
        final rightY = tester
            .widget<Scrollbar>(
              find.byKey(
                const ValueKey<String>(
                  'git-diff-working-tree-editor-y-scrollbar-lib/main.dart',
                ),
              ),
            )
            .controller!;
        expect(
          leftY.position.maxScrollExtent,
          closeTo(rightY.position.maxScrollExtent, 1),
          reason: 'virtual spacer rows should equalize the rendered panes',
        );
        leftY.jumpTo(leftY.position.maxScrollExtent * .7);
        await tester.pump();
        expect(leftY.offset, closeTo(rightY.offset, 1));

        // The real editable renderer must invalidate its spacer geometry
        // whenever the user removes or restores the edits.
        right.controller!.text = oldCode;
        for (var frame = 0; frame < 10; frame++) {
          await tester.pump(const Duration(milliseconds: 50));
        }
        expect(left.controller!.virtualRemovedBlocks, isEmpty);
        expect(right.controller!.virtualRemovedBlocks, isEmpty);
        expect(
          leftY.position.maxScrollExtent,
          closeTo(rightY.position.maxScrollExtent, 1),
          reason: 'editing back to the baseline must remove all spacer rows',
        );

        right.controller!.text = newCode;
        for (var frame = 0; frame < 10; frame++) {
          await tester.pump(const Duration(milliseconds: 50));
        }
        expect(left.controller!.virtualRemovedBlocks, isNotEmpty);
        expect(right.controller!.virtualRemovedBlocks, isNotEmpty);
        expect(
          leftY.position.maxScrollExtent,
          closeTo(rightY.position.maxScrollExtent, 1),
          reason: 'reintroducing inserts and deletes must refresh the layout',
        );

        right.controller!.text = newCode.substring(0, newCode.length - 1);
        for (var frame = 0; frame < 10; frame++) {
          await tester.pump(const Duration(milliseconds: 50));
        }
        expect(
          leftY.position.maxScrollExtent,
          closeTo(rightY.position.maxScrollExtent, 1),
          reason: 'missing trailing newline must not leave an extra visual row',
        );
      },
    );

    testWidgets(
      'native CodeForge receives exact CRLF and Unicode character highlights',
      (tester) async {
        const oldCode =
            'head\u{1f600}\r\n\tvar value = "\u{4e2d}\u{1f601}";\r\nend\r\n';
        const newCode =
            'head\u{1f600}\r\nlog();\r\n\tvar value = "\u{4e2d}\u{1f602}";\r\nend\r\n';
        final backend = FakeGitBackend()
          ..gitDiffResult = const GitDiffResult(
            files: <GitDiffFile>[
              GitDiffFile(
                path: 'lib/main.dart',
                area: .unstaged,
                status: .modified,
                lines: <GitDiffLine>[
                  GitDiffLine.hunk('@@ -1,3 +1,4 @@'),
                  GitDiffLine.context(' head\u{1f600}'),
                  GitDiffLine.deletion('-\tvar value = "\u{4e2d}\u{1f601}";'),
                  GitDiffLine.addition('+log();'),
                  GitDiffLine.addition('+\tvar value = "\u{4e2d}\u{1f602}";'),
                  GitDiffLine.context(' end'),
                ],
              ),
            ],
          )
          ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: true)] =
              Uint8List.fromList(utf8.encode(oldCode))
          ..diffBlobBytesBySide[(filePath: 'lib/main.dart', oldSide: false)] =
              Uint8List.fromList(utf8.encode(newCode));

        await _pumpDiffSurface(
          tester,
          backend: backend,
          workspaceFileService: _EditableDiffFileService(content: newCode),
          tab: _diffTab(filePath: 'lib/main.dart', title: 'main.dart unstaged'),
        );
        await tester.pumpAndSettle();
        await tester.tap(find.byTooltip('Switch to Side-by-Side View'));
        for (var frame = 0; frame < 12; frame++) {
          await tester.pump(const Duration(milliseconds: 100));
        }

        code_forge.CodeForgeController controller(String key) => tester
            .widget<code_forge.CodeForge>(find.byKey(ValueKey(key)))
            .controller!;
        final left = controller('git-diff-working-tree-original-lib/main.dart');
        final right = controller('git-diff-working-tree-editor-lib/main.dart');

        List<String> highlighted(code_forge.CodeForgeController editor) =>
            editor.searchHighlights
                .map(
                  (range) => String.fromCharCodes(
                    editor.text.runes
                        .skip(range.start)
                        .take(range.end - range.start),
                  ),
                )
                .toList();
        expect(highlighted(left), ['\u{1f601}']);
        expect(highlighted(right), ['log();', '\u{1f602}']);
        expect(left.virtualRemovedBlocks, isNotEmpty);

        // Reverting an edit must clear old highlight coordinates, not just the
        // line decorations.
        right.text = left.text;
        for (var frame = 0; frame < 10; frame++) {
          await tester.pump(const Duration(milliseconds: 50));
        }
        expect(left.searchHighlights, isEmpty);
        expect(right.searchHighlights, isEmpty);
      },
    );

    testWidgets(
      'native CodeForge scrollToLine includes preceding virtual diff spacers',
      (tester) async {
        final controller = code_forge.CodeForgeController()
          ..text =
              '${List<String>.generate(100, (index) => 'line $index').join('\n')}\n';
        final vertical = ScrollController();
        addTearDown(controller.dispose);
        addTearDown(vertical.dispose);
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: SizedBox(
                width: 700,
                height: 480,
                child: code_forge.CodeForge(
                  controller: controller,
                  verticalScrollController: vertical,
                  readOnly: true,
                  autoFocus: false,
                  lineWrap: false,
                  enableFolding: false,
                  enableGuideLines: false,
                  enableGutter: false,
                  enableNativeSyntax: false,
                  textStyle: AleraTokens.monoStyle.copyWith(height: 1.5),
                ),
              ),
            ),
          ),
        );
        await tester.pump(const Duration(milliseconds: 100));
        expect(vertical.hasClients, isTrue);
        expect(vertical.position.maxScrollExtent, greaterThan(0));

        controller.scrollToLine(60);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 350));
        await tester.pump();
        final withoutSpacers = vertical.offset;
        expect(withoutSpacers, greaterThan(0));

        controller.setGitDiffDecorations(
          removedRanges: <({int afterLine, String content})>[
            (afterLine: 10, content: '\n\n'),
          ],
          removedColor: Colors.transparent,
        );
        await tester.pump(const Duration(milliseconds: 50));
        controller.scrollToLine(60);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 350));
        await tester.pump();
        expect(
          vertical.offset - withoutSpacers,
          closeTo(54, 0.5),
          reason:
              'scrollToLine must count three 18px virtual rows before line 60',
        );
      },
    );

    testWidgets(
      'native CodeForge marks characters on their own row below virtual '
      'diff spacers',
      (tester) async {
        const marked = Color(0xFFFF0000);
        final controller = code_forge.CodeForgeController()
          ..text = '${List<String>.filled(20, 'text').join('\n')}\n';
        addTearDown(controller.dispose);
        final boundary = GlobalKey();
        await tester.pumpWidget(
          MaterialApp(
            home: Align(
              alignment: Alignment.topLeft,
              child: RepaintBoundary(
                key: boundary,
                child: SizedBox(
                  width: 400,
                  height: 360,
                  child: code_forge.CodeForge(
                    controller: controller,
                    readOnly: true,
                    autoFocus: false,
                    lineWrap: false,
                    enableFolding: false,
                    enableGuideLines: false,
                    enableGutter: false,
                    enableNativeSyntax: false,
                    innerPadding: EdgeInsets.zero,
                    matchHighlightStyle: const code_forge.MatchHighlightStyle(
                      currentMatchStyle: TextStyle(backgroundColor: marked),
                      otherMatchStyle: TextStyle(backgroundColor: marked),
                    ),
                    textStyle: AleraTokens.monoStyle.copyWith(height: 1.5),
                  ),
                ),
              ),
            ),
          ),
        );
        controller.searchHighlights = <code_forge.SearchHighlight>[
          const code_forge.SearchHighlight(start: 25, end: 29),
        ];
        controller.searchHighlightsChanged = true;
        controller.setGitDiffDecorations(
          removedRanges: <({int afterLine, String content})>[
            (afterLine: 1, content: '\n\n'),
          ],
          removedColor: Colors.transparent,
        );
        await tester.pump(const Duration(milliseconds: 100));
        await tester.pump();

        final rows = await tester.runAsync(() async {
          final image =
              await (boundary.currentContext!.findRenderObject()!
                      as RenderRepaintBoundary)
                  .toImage();
          final pixels = (await image.toByteData())!;
          final result = <int>{
            for (var y = 0; y < image.height; y++)
              for (var x = 0; x < image.width; x++)
                if (pixels.getUint32((y * image.width + x) * 4) == 0xFF0000FF)
                  y,
          };
          image.dispose();
          return result;
        });
        // Line 5 is painted on row 8: three virtual rows come before it.
        expect(rows, isNotEmpty);
        expect(rows!.reduce(math.min), greaterThanOrEqualTo(8 * 18));
        expect(rows.reduce(math.max), closeTo(9 * 18, 6));
      },
    );
  }, skip: !hasNativeDiffDll);
}
