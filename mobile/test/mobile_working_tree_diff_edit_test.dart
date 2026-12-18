import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_edit_target.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_autosave_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_autosave_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_diff_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

String digest(String text) => sha256.convert(utf8.encode(text)).toString();
const _restoreHeader =
    'diff --git a/src/a.dart b/src/a.dart\n'
    'index abc1234..def5678 100644\n--- a/src/a.dart\n+++ b/src/a.dart\n';

_Host _restoreHost() => _Host()
  ..text = 'head\nnew1\nnew2\nmid\nnew3\ntail\n'
  ..patch =
      '$_restoreHeader@@ -1,6 +1,6 @@\n head\n-old1\n-old2\n+new1\n+new2\n mid\n-old3\n+new3\n tail\n';

Future<void> _restore(WidgetTester tester, {bool singleLine = false}) async {
  await tester.tap(find.byTooltip('Restore selected change'));
  await tester.pumpAndSettle();
  await tester.tap(
    find.text(singleLine ? 'Restore one line…' : 'Restore change block'),
  );
  await tester.pumpAndSettle();
}

class _Host implements MobileRuntimeClient {
  String text = 'header\r\nnew 🐱\r\ntail\r\n';
  String patch = '@@ -1,3 +1,3 @@\n header\n-old\n+new 🐱\n tail\n';
  bool writable = true;
  bool partialStage = false;
  final partialReviews = <MobileGitPartialStageSelection>[];
  final partialApplies = <MobileGitPartialStageSelection>[];
  bool truncated = false;
  bool changeDuringRead = false;
  int patches = 0;
  int reads = 0;
  final saves = <(String, String, String, String)>[];
  @override
  bool get supportsWorkspaceGitDiffArea => true;
  @override
  bool get supportsWorkspaceGitFullContext => true;
  @override
  bool get supportsWorkspaceGitFileCompare => false;
  @override
  bool get supportsWorkspaceGitFileHistory => false;
  @override
  bool get supportsWorkingTreeReadingDiff => false;
  @override
  bool get supportsWorkspaceGitPartialStage => partialStage;
  @override
  Future<MobileGitPartialStageReview> reviewPartialStage(
    MobileGitPartialStageSelection selection,
  ) async {
    partialReviews.add(selection);
    return MobileGitPartialStageReview.parse({
      'selection': selection.toJson(),
      'token': 'a' * 64,
      'removedCount': 2,
      'addedCount': 2,
      'choices': [
        {'index': 0, 'before': 'old1', 'after': 'new1'},
        {'index': 1, 'before': 'old2', 'after': 'new2'},
      ],
      'candidateSha256': 'b' * 64,
    }, selection);
  }

  @override
  Future<String> applyPartialStage(
    MobileGitPartialStageReview review, {
    required bool confirmed,
  }) async {
    expect(confirmed, isTrue);
    partialApplies.add(review.selection);
    return 'c' * 40;
  }

  @override
  bool get supportsWorkspaceTextEdit => writable;
  @override
  bool get supportsCodexWorkspaceFiles => true;
  @override
  bool get supportsLanguageNavigation => false;
  @override
  Future<MobileWorkspaceFileDiff> diffWorkspaceFileArea({
    required String workspaceId,
    required String relativePath,
    required MobileGitDiffArea area,
    bool fullContext = false,
  }) async {
    patches++;
    return MobileWorkspaceFileDiff(
      relativePath: relativePath,
      patch: patch,
      area: area.name,
      fullContext: fullContext,
      truncated: truncated,
    );
  }

  @override
  Future<MobileWorkspaceFileRange> readWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    String? cwd,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  }) async {
    reads++;
    final bytes = utf8.encode(text);
    final end = (offset + length).clamp(offset, bytes.length);
    if (changeDuringRead) patch = '@@ -1 +1 @@\n-old\n+different\n';
    return MobileWorkspaceFileRange(
      relativePath: relativePath,
      offset: offset,
      nextOffset: end,
      totalBytes: bytes.length,
      isText: true,
      mimeType: 'text/plain',
      bytes: bytes.sublist(offset, end),
    );
  }

  @override
  Future<MobileWorkspaceTextSaveResult> saveWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String expectedSha256,
    required String text,
  }) async {
    saves.add((workspaceId, relativePath, expectedSha256, text));
    if (expectedSha256 != digest(this.text)) {
      throw const MobileRuntimeConflictException(
        code: 'mobile_workspace_file_changed',
        message: 'changed',
      );
    }
    this.text = text;
    patch = '@@ -1 +1 @@\n-old\n+saved\n';
    return MobileWorkspaceTextSaveResult(
      relativePath: relativePath,
      sha256: digest(text),
      sizeBytes: utf8.encode(text).length,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _AutosaveEnabled implements MobileEditorAutosaveRepository {
  @override
  Future<MobileEditorAutosavePrefs> load() async =>
      const MobileEditorAutosavePrefs(enabled: true);
  @override
  Future<void> save(MobileEditorAutosavePrefs prefs) async {}
}

class _Connection extends HostConnectionController {
  _Connection(this.host);
  final MobileRuntimeClient host;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => host;
  void replace(MobileRuntimeClient host) {
    state = AsyncData(host);
  }
}

Future<_Connection> _mountDiff(
  WidgetTester tester,
  _Host host, {
  MobileGitDiffArea area = MobileGitDiffArea.unstaged,
  bool Function(String)? blocked,
  bool autosave = false,
}) async {
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  final connection = _Connection(host);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2((_) => connection),
        if (autosave)
          mobileEditorAutosaveRepositoryProvider.overrideWith(
            (_) => _AutosaveEnabled(),
          ),
      ],
      child: MaterialApp(
        home: WorkspaceFileDiffScreen(
          hostId: 'host',
          workspaceId: 'ws',
          relativePath: 'src/a.dart',
          area: area,
          editTargetBlocked: blocked,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return connection;
}

Future<void> openEditor(WidgetTester tester) async {
  await tester.tap(find.byTooltip('Edit working file'));
  await tester.pumpAndSettle();
}

EditableText editor(WidgetTester tester) => tester.widget<EditableText>(
  find
      .descendant(
        of: find.byType(WorkspaceTextEditorScreen),
        matching: find.byType(EditableText),
      )
      .last,
);

Future<void> save(WidgetTester tester) async {
  await tester.tap(find.byTooltip('Save file'));
  await tester.pumpAndSettle();
  await tester.tap(find.widgetWithText(FilledButton, 'Save'));
  await tester.pumpAndSettle();
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets(
    'stage one selected line reviews exact selection then confirms once',
    (tester) async {
      final host = _restoreHost()..partialStage = true;
      final initial = host.text;
      await _mountDiff(tester, host);
      await tester.tap(find.byTooltip('Stage selected change'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Stage one line…'));
      await tester.pumpAndSettle();
      expect(find.text('Choose one line to Stage'), findsOneWidget);
      expect(host.partialApplies, isEmpty);
      await tester.tap(find.text('Change line 2'));
      await tester.pumpAndSettle();
      expect(find.text('Stage selected line?'), findsOneWidget);
      expect(find.text('After: new2'), findsOneWidget);
      expect(host.partialReviews.length, 2);
      expect(host.partialReviews.last.lineIndex, 1);
      expect(host.partialReviews.last.patchSha256, digest(host.patch));
      expect(host.partialApplies, isEmpty);
      await tester.tap(find.widgetWithText(FilledButton, 'Stage'));
      await tester.pumpAndSettle();
      expect(host.partialApplies.single.lineIndex, 1);
      expect(host.partialApplies.single.area, MobileGitDiffArea.unstaged);
      expect(host.text, initial);
      expect(host.saves, isEmpty);
      expect(host.patches, 2);
    },
  );
  testWidgets(
    'unstage block cancel does not write; confirming refreshes index view',
    (tester) async {
      final host = _restoreHost()..partialStage = true;
      await _mountDiff(tester, host, area: MobileGitDiffArea.staged);
      Future<void> choose() async {
        await tester.tap(find.byTooltip('Unstage selected change'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Unstage change block'));
        await tester.pumpAndSettle();
      }

      await choose();
      expect(find.text('Unstage change block?'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(host.partialApplies, isEmpty);
      await choose();
      await tester.tap(find.widgetWithText(FilledButton, 'Unstage'));
      await tester.pumpAndSettle();
      expect(host.partialApplies.single.area, MobileGitDiffArea.staged);
      expect(host.partialApplies.single.lineIndex, isNull);
      expect(host.saves, isEmpty);
    },
  );
  testWidgets('old Host hides partial index changes', (tester) async {
    await _mountDiff(tester, _restoreHost());
    expect(find.byTooltip('Stage selected change'), findsNothing);
  });
  testWidgets('replacement Host blocks a pending index confirmation', (
    tester,
  ) async {
    final host = _restoreHost()..partialStage = true;
    final connection = await _mountDiff(tester, host);
    await tester.tap(find.byTooltip('Stage selected change'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Stage change block'));
    await tester.pumpAndSettle();
    final replacement = _restoreHost()..partialStage = true;
    connection.replace(replacement);
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Stage'));
    await tester.pumpAndSettle();
    expect(host.partialApplies, isEmpty);
    expect(replacement.partialApplies, isEmpty);
  });
  testWidgets(
    'restore a block creates an explicit unsaved draft, preserves other changes, then saves',
    (tester) async {
      final host = _restoreHost();
      final initial = host.text;
      await _mountDiff(tester, host, autosave: true);
      await _restore(tester);
      expect(find.byType(WorkspaceTextEditorScreen), findsOneWidget);
      expect(
        find.textContaining('Change block restored to draft'),
        findsOneWidget,
      );
      const expected = 'head\nold1\nold2\nmid\nnew3\ntail\n';
      expect(editor(tester).controller.text, expected);
      expect(host.text, initial);
      expect(host.saves, isEmpty);
      expect(host.patches, 3);
      await tester.pump(const Duration(seconds: 10));
      expect(host.saves, isEmpty);
      await save(tester);
      expect(host.saves.single, (
        'ws',
        'src/a.dart',
        digest(initial),
        expected,
      ));
      expect(host.patches, 5);
      expect(find.byType(WorkspaceTextEditorScreen), findsNothing);
    },
  );
  testWidgets(
    'line restoration shows exact choices and only restores the chosen line',
    (tester) async {
      final host = _restoreHost();
      await _mountDiff(tester, host);
      await _restore(tester, singleLine: true);
      expect(find.text('Choose a line to restore to draft'), findsOneWidget);
      expect(
        find.textContaining('Current: new2\nRestore: old2'),
        findsOneWidget,
      );
      await tester.tap(find.text('Change line 2'));
      await tester.pumpAndSettle();
      expect(
        editor(tester).controller.text,
        'head\nnew1\nold2\nmid\nnew3\ntail\n',
      );
      expect(host.saves, isEmpty);
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Discard'));
      await tester.pumpAndSettle();
      expect(host.text, 'head\nnew1\nnew2\nmid\nnew3\ntail\n');
      expect(host.saves, isEmpty);
    },
  );
  testWidgets(
    'changed index diff before Save refuses write and keeps restoration draft',
    (tester) async {
      final host = _restoreHost();
      await _mountDiff(tester, host);
      await _restore(tester);
      final draft = editor(tester).controller.text;
      host.patch = host.patch.replaceAll('-old1', '-index changed');
      await save(tester);
      expect(host.saves, isEmpty);
      expect(editor(tester).controller.text, draft);
      expect(
        find.text(
          'Could not save text changes. Autosave is paused. Use Save to retry.',
        ),
        findsOneWidget,
      );
    },
  );
  testWidgets('normalized full diff is not a literal restoration source', (
    tester,
  ) async {
    final host = _restoreHost()
      ..text = 'head\r\nnew1\r\nnew2\r\nmid\r\nnew3\r\ntail\r\n';
    await _mountDiff(tester, host);
    await _restore(tester);
    expect(find.byType(WorkspaceTextEditorScreen), findsNothing);
    expect(
      find.text(
        'Unable to open the current working file. Refresh the diff and retry.',
      ),
      findsOneWidget,
    );
    expect(host.saves, isEmpty);
  });
  test('exact line resolution handles CRLF and supplementary Unicode', () {
    expect(
      mobileGitPatchEditOffset('🐱\r\nfoo\n', (line: 2, evidence: 'foo')),
      4,
    );
    expect(
      mobileGitPatchEditOffset('foo\n', (line: 1, evidence: 'bar')),
      isNull,
    );
    expect(mobileGitPatchEditOffset('foo', (line: 2, evidence: 'foo')), isNull);
    expect(mobileGitPatchEditOffset('foo\n', (line: 2, evidence: '')), isNull);
  });
  testWidgets(
    'diff edit opens verified line with original reference and refreshes on exact save',
    (tester) async {
      final host = _Host();
      final initial = host.text;
      await _mountDiff(tester, host);
      await openEditor(tester);
      expect(find.byType(WorkspaceTextEditorScreen), findsOneWidget);
      expect(find.text('Original diff · read-only snapshot'), findsOneWidget);
      expect(editor(tester).controller.text, initial);
      expect(editor(tester).controller.selection.baseOffset, 8);
      expect(host.patches, 2);
      expect(host.reads, 1);
      await tester.tap(find.byTooltip('Original diff reference'));
      await tester.pumpAndSettle();
      expect(find.text('Original diff · read-only snapshot'), findsNothing);
      editor(tester).controller.text = 'saved\n';
      await tester.pumpAndSettle();
      await save(tester);
      expect(host.saves.single, (
        'ws',
        'src/a.dart',
        digest(initial),
        'saved\n',
      ));
      expect(find.byType(WorkspaceTextEditorScreen), findsNothing);
      expect(host.patches, 3);
    },
  );
  testWidgets('staged patches never authorize editing', (tester) async {
    final host = _Host();
    await _mountDiff(tester, host, area: MobileGitDiffArea.staged);
    expect(find.byTooltip('Edit working file'), findsNothing);
    expect(find.byTooltip('Restore selected change'), findsNothing);
    expect(host.reads, 0);
  });
  testWidgets('truncated patch disables editing', (tester) async {
    final host = _Host()..truncated = true;
    await _mountDiff(tester, host);
    final button = tester.widget<IconButton>(
      find.byWidgetPredicate(
        (widget) =>
            widget is IconButton && widget.tooltip == 'Edit working file',
      ),
    );
    expect(button.onPressed, isNull);
    expect(host.reads, 0);
  });
  testWidgets('read-only Host does not expose working file editing', (
    tester,
  ) async {
    final host = _Host()..writable = false;
    await _mountDiff(tester, host);
    expect(find.byTooltip('Edit working file'), findsNothing);
    expect(host.reads, 0);
  });
  testWidgets('short viewport still shows original diff without losing draft', (
    tester,
  ) async {
    final host = _Host();
    await _mountDiff(tester, host);
    await openEditor(tester);
    editor(tester).controller.text = 'draft';
    await tester.pumpAndSettle();
    tester.view.physicalSize = const Size(390, 400);
    await tester.pumpAndSettle();
    expect(find.text('Original diff · read-only snapshot'), findsNothing);
    await tester.tap(find.byTooltip('Original diff reference'));
    await tester.pumpAndSettle();
    expect(find.text('Original diff · read-only snapshot'), findsOneWidget);
    await tester.tap(find.byTooltip('Close original diff'));
    await tester.pumpAndSettle();
    expect(editor(tester).controller.text, 'draft');
    expect(host.saves, isEmpty);
  });
  testWidgets(
    'untracked diff edits the complete working file and cancel preserves disk',
    (tester) async {
      final host = _Host()
        ..text = 'new file\n'
        ..patch = '@@ -0,0 +1 @@\n+new file\n';
      await _mountDiff(tester, host, area: MobileGitDiffArea.untracked);
      await openEditor(tester);
      expect(editor(tester).controller.text, 'new file\n');
      editor(tester).controller.text = 'unsaved draft';
      await tester.pumpAndSettle();
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.text('Discard edits?'), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, 'Discard'));
      await tester.pumpAndSettle();
      expect(find.byType(WorkspaceTextEditorScreen), findsNothing);
      expect(host.text, 'new file\n');
      expect(host.saves, isEmpty);
    },
  );
  testWidgets('retained draft blocks opening another editable copy', (
    tester,
  ) async {
    final host = _Host();
    await _mountDiff(tester, host, blocked: (_) => true);
    await openEditor(tester);
    expect(find.byType(WorkspaceTextEditorScreen), findsNothing);
    expect(
      find.textContaining('already has an unsaved editor draft'),
      findsOneWidget,
    );
    expect(host.reads, 0);
  });
  testWidgets('stale patch during file download requires a fresh review', (
    tester,
  ) async {
    final host = _Host()..changeDuringRead = true;
    await _mountDiff(tester, host);
    await openEditor(tester);
    expect(find.byType(WorkspaceTextEditorScreen), findsNothing);
    expect(find.textContaining('working diff changed'), findsOneWidget);
    expect(host.patches, 3);
    expect(host.saves, isEmpty);
  });
  testWidgets('disk conflicts retain the draft and refuse overwrite', (
    tester,
  ) async {
    final host = _Host();
    await _mountDiff(tester, host);
    await openEditor(tester);
    editor(tester).controller.text = 'draft';
    await tester.pumpAndSettle();
    host.text = 'desktop changed';
    await save(tester);
    expect(host.text, 'desktop changed');
    expect(editor(tester).controller.text, 'draft');
    expect(
      find.textContaining('This file changed on the host'),
      findsOneWidget,
    );
  });
  testWidgets(
    'replacement Host cannot save a draft prepared on the old connection',
    (tester) async {
      final host = _Host();
      final connection = await _mountDiff(tester, host);
      await openEditor(tester);
      editor(tester).controller.text = 'draft';
      await tester.pumpAndSettle();
      final replacement = _Host();
      connection.replace(replacement);
      await tester.pumpAndSettle();
      await save(tester);
      expect(host.saves, isEmpty);
      expect(replacement.saves, isEmpty);
      expect(editor(tester).controller.text, 'draft');
      expect(
        find.text(
          'Could not save text changes. Autosave is paused. Use Save to retry.',
        ),
        findsOneWidget,
      );
    },
  );
}
