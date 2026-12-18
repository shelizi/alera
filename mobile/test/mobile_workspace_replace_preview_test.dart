import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart'
    show MobileRuntimeConflictException;
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_replace_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_content_search_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_replace_preview_screen.dart';
import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:crypto/crypto.dart' as crypto;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

String sha(String text) => crypto.sha256.convert(utf8.encode(text)).toString();

MobileWorkspaceTextSaveResult ack(MobileReplaceWriteRequest file) =>
    MobileWorkspaceTextSaveResult(
      relativePath: file.relativePath,
      sha256: sha(file.newText),
      sizeBytes: file.newBytes,
    );

MobileWorkspaceTextPreview snapshot(
  String path,
  String text, {
  bool bom = false,
  bool truncated = false,
}) {
  final raw = bom ? '\ufeff$text' : text;
  return MobileWorkspaceTextPreview(
    relativePath: path,
    text: text,
    isText: true,
    totalBytes: utf8.encode(raw).length,
    truncated: truncated,
    mimeType: 'text/plain',
    originalSha256: sha(raw),
  );
}

MobileWorkspaceContentHit hit(
  String path,
  String text,
  int line,
  int column, {
  String matched = 'needle',
  MobileWorkspaceRegexCaptures? captures,
}) => MobileWorkspaceContentHit(
  relativePath: path,
  line: line,
  column: column,
  matched: matched,
  before: 'untrusted excerpt',
  after: '',
  textSha256: sha(text),
  captures: captures,
);

void main() {
  test(
    'undo restores exact raw bytes for confirmed writes and skips newer edits',
    () async {
      const text = '😀猫12 needle\r\n';
      final a = planMobileWorkspaceReplacement(snapshot('a', text, bom: true), [
        hit('a', text, 1, 7, matched: 'needle'),
      ], '');
      final b = planMobileWorkspaceReplacement(snapshot('b', 'needle'), [
        hit('b', 'needle', 1, 1),
      ], 'changed');
      final c = planMobileWorkspaceReplacement(snapshot('c', 'needle'), [
        hit('c', 'needle', 1, 1),
      ], 'changed');
      final d = planMobileWorkspaceReplacement(snapshot('d', 'needle'), [
        hit('d', 'needle', 1, 1),
      ], 'changed');
      expect(originalMobileWorkspaceReplacementText(a), '\ufeff$text');
      final disk = {
        'a': a.newText,
        'b': 'agent edit',
        'c': c.newText,
        'd': d.newText,
      };
      final writes = <String>[];
      final outcomes = await undoMobileWorkspaceReplacement(
        applied: [
          MobileReplaceWriteOutcome(a, MobileReplaceWriteStatus.saved),
          MobileReplaceWriteOutcome(b, MobileReplaceWriteStatus.saved),
          MobileReplaceWriteOutcome(c, MobileReplaceWriteStatus.unconfirmed),
          MobileReplaceWriteOutcome(d, MobileReplaceWriteStatus.notAttempted),
        ],
        shouldContinue: () => true,
        write: (request) async {
          writes.add(request.relativePath);
          if (sha(disk[request.relativePath]!) != request.expectedSha256) {
            throw const MobileRuntimeConflictException(
              code: 'mobile_workspace_file_changed',
              message: 'changed',
            );
          }
          disk[request.relativePath] = request.newText;
          return ack(request);
        },
      );
      expect(writes, ['b', 'a']);
      expect(outcomes.map((o) => o.status), [
        MobileReplaceWriteStatus.conflict,
        MobileReplaceWriteStatus.saved,
      ]);
      expect(disk, {
        'a': '\ufeff$text',
        'b': 'agent edit',
        'c': c.newText,
        'd': d.newText,
      });
    },
  );

  test(
    'undo stops dispatch after cancellation or uncertain acknowledgement',
    () async {
      const text = 'needle';
      final applied = [
        for (final path in ['a', 'b'])
          MobileReplaceWriteOutcome(
            planMobileWorkspaceReplacement(snapshot(path, text), [
              hit(path, text, 1, 1),
            ], 'longer'),
            MobileReplaceWriteStatus.saved,
          ),
      ];
      var current = true;
      final writes = <String>[];
      final cancelled = await undoMobileWorkspaceReplacement(
        applied: applied,
        shouldContinue: () => current,
        write: (request) async {
          writes.add(request.relativePath);
          expect(request.expectedSha256, sha('longer'));
          expect(request.newText, text);
          current = false;
          return ack(request);
        },
      );
      expect(writes, ['b']);
      expect(cancelled.map((o) => o.status), [
        MobileReplaceWriteStatus.saved,
        MobileReplaceWriteStatus.notAttempted,
      ]);
      writes.clear();
      final unknown = await undoMobileWorkspaceReplacement(
        applied: applied,
        shouldContinue: () => true,
        write: (request) async {
          writes.add(request.relativePath);
          throw TimeoutException('response lost');
        },
      );
      expect(writes, ['b']);
      expect(unknown.map((o) => o.status), [
        MobileReplaceWriteStatus.unconfirmed,
        MobileReplaceWriteStatus.notAttempted,
      ]);
    },
  );

  test('undo reconstructs varied-length replacements including adjacent deletes and BOM-like literal', () {
    const text = 'needle needle needle\r\n';
    final plan = planMobileWorkspaceReplacement(
      snapshot('a', text, bom: true),
      [hit('a', text, 1, 1), hit('a', text, 1, 8), hit('a', text, 1, 15)],
      '',
    );
    expect(originalMobileWorkspaceReplacementText(plan), '\ufeff$text');
    final startsBom = planMobileWorkspaceReplacement(snapshot('b', 'needle'), [
      hit('b', 'needle', 1, 1),
    ], '\ufeffx');
    expect(startsBom.hadBom, isFalse);
    expect(originalMobileWorkspaceReplacementText(startsBom), 'needle');
  });

  testWidgets('confirmed batch undo restores saved file exactly once', (
    tester,
  ) async {
    const text = 'needle';
    final disk = {'a': text, 'b': text};
    final writes = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        home: WorkspaceReplacePreviewScreen(
          hits: [hit('a', text, 1, 1), hit('b', text, 1, 1)],
          partialSearch: false,
          read: (path) async => snapshot(path, disk[path]!),
          write: (request) async {
            expect(request.expectedSha256, sha(disk[request.relativePath]!));
            disk[request.relativePath] = request.newText;
            writes.add(request.relativePath);
            return ack(request);
          },
        ),
      ),
    );
    await tester.enterText(
      find.byKey(const ValueKey('workspace-replace-literal')),
      'x',
    );
    await tester.tap(find.text('Select all loaded'));
    await tester.pump();
    await tester.ensureVisible(find.text('Preview selected replacements'));
    await tester.tap(find.text('Preview selected replacements'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Apply verified replacements'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Apply'));
    await tester.pumpAndSettle();
    expect(writes, ['a', 'b']);
    expect(disk, {'a': 'x', 'b': 'x'});
    await tester.tap(find.text('Undo saved files'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(writes, ['a', 'b']);
    await tester.tap(find.text('Undo saved files'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();
    expect(writes, ['a', 'b', 'b', 'a']);
    expect(disk, {'a': text, 'b': text});
    expect(find.textContaining('2 restored'), findsOneWidget);
    expect(find.text('Undo saved files'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('regex preview expands captures and can switch to literal mode', (
    tester,
  ) async {
    const text = 'abc12';
    final item = hit(
      'a',
      text,
      1,
      1,
      matched: text,
      captures: MobileWorkspaceRegexCaptures.fromJson({
        'ranges': [
          [0, 5],
          [0, 3],
          [3, 5],
        ],
        'names': {'word': 1},
      }, text),
    );
    final locale = ValueNotifier<Locale>(const Locale('en'));
    addTearDown(locale.dispose);
    final screen = WorkspaceReplacePreviewScreen(
      hits: [item],
      partialSearch: false,
      regexSearch: true,
      read: (path) async => snapshot(path, text),
    );
    await tester.pumpWidget(
      ValueListenableBuilder<Locale>(
        valueListenable: locale,
        builder: (_, value, _) => MaterialApp(
          locale: value,
          supportedLocales: mobileSupportedLocales,
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          home: screen,
        ),
      ),
    );
    final field = find.byKey(const ValueKey('workspace-replace-literal'));
    expect(
      tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value,
      isTrue,
    );
    await tester.enterText(field, r'$2-$1');
    for (final (language, wording) in [
      (const Locale('zh', 'TW'), '完整比對'),
      (const Locale('zh', 'CN'), '完整匹配'),
      (const Locale('ja'), '一致全体'),
      (const Locale('en'), 'whole match'),
    ]) {
      locale.value = language;
      await tester.pumpAndSettle();
      final hint = tester.widget<SwitchListTile>(find.byType(SwitchListTile));
      final help = find.textContaining(wording);
      expect(help, findsOneWidget);
      for (final token in [r'$0', r'$1', r'${name}', r'$$']) {
        expect(tester.widget<Text>(help).data, contains(token));
      }
      expect(hint.value, isTrue);
      expect(tester.widget<TextField>(field).controller?.text, r'$2-$1');
    }

    await tester.ensureVisible(find.text('Select all loaded'));
    await tester.tap(find.text('Select all loaded'));
    await tester.pump();
    await tester.ensureVisible(find.text('Preview selected replacements'));
    await tester.tap(find.text('Preview selected replacements'));
    await tester.pumpAndSettle();
    expect(find.textContaining('12-abc', findRichText: true), findsOneWidget);
    await tester.tap(find.text('Back to selection'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.byType(SwitchListTile));
    await tester.tap(find.byType(SwitchListTile));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Preview selected replacements'));
    await tester.tap(find.text('Preview selected replacements'));
    await tester.pumpAndSettle();
    expect(find.textContaining(r'$2-$1', findRichText: true), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  test('Rust capture ranges expand numbered, named, optional and dollar references', () {
    const text = '😀猫12 😀猫\r\n';
    final first = hit(
      'a',
      text,
      1,
      1,
      matched: '😀猫12',
      captures: MobileWorkspaceRegexCaptures.fromJson({
        'ranges': [
          [0, 5],
          [0, 2],
          [2, 3],
          [3, 5],
        ],
        'names': {'word': 2},
      }, '😀猫12'),
    );
    final second = hit(
      'a',
      text,
      1,
      7,
      matched: '😀猫',
      captures: MobileWorkspaceRegexCaptures.fromJson({
        'ranges': [
          [0, 3],
          [0, 2],
          [2, 3],
          null,
        ],
        'names': {'word': 2},
      }, '😀猫'),
    );
    final plan = planMobileWorkspaceReplacement(
      snapshot('a', text, bom: true),
      [first, second],
      r'${word}-$3-$1-$$-$0',
      expandCaptures: true,
    );
    expect(plan.newText, '\ufeff猫-12-😀-\$-😀猫12 猫--😀-\$-😀猫\r\n');
    expect(plan.changes[0].replacement, '猫-12-😀-\$-😀猫12');
    expect(plan.changes[1].replacement, '猫--😀-\$-😀猫');
    expect(
      () => expandMobileWorkspaceRegexReplacement(r'$99', first),
      throwsFormatException,
    );
    expect(
      () => expandMobileWorkspaceRegexReplacement(r'$missing', first),
      throwsFormatException,
    );
    expect(
      () => expandMobileWorkspaceRegexReplacement(r'$1', hit('a', text, 1, 1)),
      throwsFormatException,
    );
    expect(
      planMobileWorkspaceReplacement(snapshot('a', text), [
        first,
      ], r'$1').newText,
      r'$1'
      ' 😀猫\r\n',
    );
  });

  test(
    'invalid capture offsets and names cannot reach the replacement planner',
    () {
      for (final metadata in [
        {
          'ranges': [
            [0, 3],
            [1, 2],
          ],
          'names': {},
        },
        {
          'ranges': [
            [0, 2],
          ],
          'names': {},
        },
        {
          'ranges': [
            [0, 3],
            [0, 2],
          ],
          'names': {'bad': 2},
        },
        {
          'ranges': [
            [0, 3],
            [-1, 2],
          ],
          'names': {},
        },
      ]) {
        expect(
          () => MobileWorkspaceRegexCaptures.fromJson(metadata, '😀猫'),
          throwsFormatException,
        );
      }
      final json = <String, Object?>{
        'relativePath': 'a',
        'line': 1,
        'column': 1,
        'matched': '😀猫',
        'before': '',
        'after': '',
        'textSha256': sha('😀猫'),
        'captures': {
          'ranges': [
            [0, 3],
            [0, 2],
          ],
          'names': {'emoji': 1},
        },
      };
      final decoded = MobileWorkspaceContentHit.fromJson(json);
      expect(expandMobileWorkspaceRegexReplacement(r'$emoji', decoded), '😀');
      json.remove('captures');
      expect(MobileWorkspaceContentHit.fromJson(json).captures, isNull);
    },
  );

  test('amplified regex replacement is bounded before preview creation', () {
    final text = ('a' * 512 + '\n') * 4;
    final hits = [
      for (var i = 1; i <= 4; i++)
        hit(
          'a',
          text,
          i,
          1,
          matched: 'a' * 512,
          captures: MobileWorkspaceRegexCaptures.fromJson({
            'ranges': [
              [0, 512],
            ],
            'names': {},
          }, 'a' * 512),
        ),
    ];
    expect(
      () => planMobileWorkspaceReplacement(
        snapshot('a', text),
        hits,
        r'$0' * 256,
        expandCaptures: true,
      ),
      throwsFormatException,
    );
  });

  test(
    'real byte-range preview preserves BOM and rejects malformed UTF8',
    () async {
      const text = '😀 needle\r\n';
      final bytes = utf8.encode('\ufeff$text');
      final offsets = <int>[];
      final loaded = await loadWorkspaceTextPreview((offset, length) async {
        offsets.add(offset);
        final end = (offset + 5).clamp(offset, bytes.length);
        return MobileWorkspaceFileRange(
          relativePath: 'a.txt',
          offset: offset,
          nextOffset: end,
          totalBytes: bytes.length,
          mimeType: 'text/plain',
          isText: true,
          bytes: bytes.sublist(offset, end),
        );
      }, maxBytes: maxMobileWorkspaceTextEditBytes);
      expect(offsets, [0, 5, 10, 15]);
      expect(loaded.text, text);
      expect(loaded.originalSha256, sha('\ufeff$text'));
      final plan = planMobileWorkspaceReplacement(loaded, [
        hit('a.txt', text, 1, 4),
      ], 'updated');
      expect(plan.newText, '\ufeff😀 updated\r\n');
      final malformed = await loadWorkspaceTextPreview(
        (offset, length) async => MobileWorkspaceFileRange(
          relativePath: 'a.txt',
          offset: 0,
          nextOffset: 2,
          totalBytes: 2,
          mimeType: 'text/plain',
          isText: true,
          bytes: [0xff, 0x61],
        ),
      );
      expect(malformed.originalSha256, isNull);
      expect(
        () => planMobileWorkspaceReplacement(malformed, [
          hit('a.txt', malformed.text, 1, 2, matched: 'a'),
        ], 'b'),
        throwsFormatException,
      );
    },
  );

  testWidgets('narrow replacement screen virtualizes selected matches', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final text = 'needle\n' * 200;
    final hits = List.generate(200, (i) => hit('a.txt', text, i + 1, 1));
    await tester.pumpWidget(
      MaterialApp(
        home: WorkspaceReplacePreviewScreen(
          hits: hits,
          partialSearch: false,
          read: (path) async => snapshot(path, text),
        ),
      ),
    );
    await tester.scrollUntilVisible(
      find.text('a.txt'),
      180,
      scrollable: find.byType(Scrollable).first,
    );
    await tester.tap(find.text('a.txt'));
    await tester.pumpAndSettle();
    expect(find.byType(CheckboxListTile).evaluate().length, lessThan(30));
    expect(find.byKey(const ValueKey('replace-select-hit-199')), findsNothing);
    expect(tester.takeException(), isNull);
  });

  test(
    'immutable plan verifies UTF16 positions and preserves CRLF and BOM',
    () {
      const text = '😀 needle needle\r\nneedle\r\n';
      final first = hit('a.txt', text, 1, 4);
      final second = hit('a.txt', text, 1, 11);
      final third = hit('a.txt', text, 2, 1);
      final source = snapshot('a.txt', text, bom: true);
      final plan = planMobileWorkspaceReplacement(source, [
        third,
        first,
        second,
      ], 'needleX');
      expect(plan.newText, '\ufeff😀 needleX needleX\r\nneedleX\r\n');
      expect(plan.expectedSha256, sha('\ufeff$text'));
      expect(plan.textSha256, sha(text));
      expect(plan.changedCount, 3);
      expect(plan.changes.map((change) => change.hit), [first, second, third]);
      expect(plan.changes.first.excerpt.before, '😀 ');
      expect(plan.newBytes, source.totalBytes + 3);
      expect(() => plan.changes.clear(), throwsUnsupportedError);
      final single = planMobileWorkspaceReplacement(source, [second], '');
      expect(single.newText, '\ufeff😀 needle \r\nneedle\r\n');
      expect(single.changedCount, 1);
      final unchanged = planMobileWorkspaceReplacement(source, [
        first,
      ], 'needle');
      expect(unchanged.changedCount, 0);
      expect(unchanged.newText, '\ufeff$text');
    },
  );

  test('rejects changed snapshots, invalid byte identity, duplicate and overlapping matches', () {
    const text = '😀 needle needle\n';
    final match = hit('a.txt', text, 1, 4);
    final source = snapshot('a.txt', text);
    for (final bad in [
      snapshot('a.txt', '$text!'),
      snapshot('other.txt', text),
      snapshot('a.txt', text, truncated: true),
      MobileWorkspaceTextPreview(
        relativePath: 'a.txt',
        text: text,
        isText: true,
        totalBytes: source.totalBytes,
        truncated: false,
        mimeType: 'text/plain',
        originalSha256: 'a' * 64,
      ),
    ]) {
      expect(
        () => planMobileWorkspaceReplacement(bad, [match], 'x'),
        throwsFormatException,
      );
    }
    expect(
      () => planMobileWorkspaceReplacement(source, [match, match], 'x'),
      throwsFormatException,
    );
    expect(
      () => planMobileWorkspaceReplacement(source, [
        match,
        hit('a.txt', text, 1, 6, matched: 'edle'),
      ], 'x'),
      throwsFormatException,
    );
    expect(
      () => planMobileWorkspaceReplacement(source, [
        hit('a.txt', text, 1, 3),
      ], 'x'),
      throwsFormatException,
    );
    expect(
      () => planMobileWorkspaceReplacement(source, [
        hit('a.txt', text, 1, 2, matched: text.substring(1, 2)),
      ], 'x'),
      throwsFormatException,
    );
    expect(
      () => planMobileWorkspaceReplacement(source, [match], 'bad\nline'),
      throwsFormatException,
    );
    expect(
      () => planMobileWorkspaceReplacement(source, [match], '😀' * 129),
      throwsFormatException,
    );
    final large = "needle${'x' * (maxMobileWorkspaceTextEditBytes - 6)}";
    expect(
      () => planMobileWorkspaceReplacement(snapshot('big', large), [
        hit('big', large, 1, 1),
      ], 'longer!'),
      throwsFormatException,
    );
  });

  test('reads each selected file once, reports stale files and stops after cancellation', () async {
    const text = 'needle needle';
    final hits = [
      hit('a', text, 1, 1),
      hit('b', text, 1, 1),
      hit('a', text, 1, 8),
    ];
    final reads = <String>[];
    final result = await prepareMobileWorkspaceReplacePreview(
      hits: hits,
      replacement: 'x',
      isCurrent: () => true,
      read: (path) async {
        reads.add(path);
        return snapshot(path, path == 'a' ? text : 'changed');
      },
    );
    expect(reads, ['a', 'b']);
    expect(result!.files.single.newText, 'x x');
    expect(result.issues.single.relativePath, 'b');
    expect(result.complete, false);
    expect(result.selectedMatches, 3);
    var current = true;
    reads.clear();
    final cancelled = await prepareMobileWorkspaceReplacePreview(
      hits: hits,
      replacement: 'x',
      isCurrent: () => current,
      read: (path) async {
        reads.add(path);
        current = false;
        return snapshot(path, text);
      },
    );
    expect(cancelled, isNull);
    expect(reads, ['a']);
    reads.clear();
    await expectLater(
      prepareMobileWorkspaceReplacePreview(
        hits: List.generate(33, (i) => hit('file$i', text, 1, 1)),
        replacement: 'x',
        isCurrent: () => true,
        read: (path) async {
          reads.add(path);
          return snapshot(path, text);
        },
      ),
      throwsFormatException,
    );
    expect(reads, isEmpty);
  });

  testWidgets(
    'select individual match and whole file, preview verified changes without writes',
    (tester) async {
      const text = 'needle needle';
      final reads = <String>[];
      final hits = [
        hit('a', text, 1, 1),
        hit('a', text, 1, 8),
        hit('b', text, 1, 1),
      ];
      await tester.pumpWidget(
        MaterialApp(
          home: WorkspaceReplacePreviewScreen(
            hits: hits,
            partialSearch: true,
            read: (path) async {
              reads.add(path);
              return snapshot(path, text);
            },
          ),
        ),
      );
      expect(find.textContaining('Search is partial'), findsOneWidget);
      expect(reads, isEmpty);
      await tester.tap(find.text('a'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.byKey(const ValueKey('replace-select-hit-1')),
      );
      await tester.tap(find.byKey(const ValueKey('replace-select-hit-1')));
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.byKey(const ValueKey('replace-select-file-b')),
      );
      await tester.tap(find.byKey(const ValueKey('replace-select-file-b')));
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.byKey(const ValueKey('workspace-replace-literal')),
      );
      await tester.enterText(
        find.byKey(const ValueKey('workspace-replace-literal')),
        'updated',
      );
      await tester.pump();
      expect(find.text('2 matches in 2 files selected'), findsOneWidget);
      await tester.ensureVisible(find.text('Preview selected replacements'));
      await tester.tap(find.text('Preview selected replacements'));
      await tester.pumpAndSettle();
      expect(reads, ['a', 'b']);
      expect(find.text('2 changes in 2 verified files'), findsOneWidget);
      expect(
        find.text('Selected snapshots verified. No files written.'),
        findsOneWidget,
      );
      expect(find.text('Line 1 · Column 8'), findsOneWidget);
      expect(find.text('Line 1 · Column 1'), findsOneWidget);
      expect(find.text('Back to selection'), findsOneWidget);
      await tester.tap(find.text('Back to selection'));
      await tester.pumpAndSettle();
      expect(find.text('2 matches in 2 files selected'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'search opens replacement preview of loaded results and reports stale file',
    (tester) async {
      const text = 'needle';
      final hits = [hit('a', text, 1, 1)];
      await tester.pumpWidget(
        MaterialApp(
          home: WorkspaceContentSearchScreen(
            search: (_, _) async => MobileWorkspaceContentSearchResult(
              items: hits,
              scannedFiles: 1,
              skippedFiles: 0,
              limited: true,
            ),
            openHit: (_) async {},
            quickOpen: () async {},
            readForReplace: (path) async => snapshot(path, 'changed'),
          ),
        ),
      );
      await tester.enterText(find.byType(TextField), 'needle');
      await tester.pump();
      await tester.tap(find.byTooltip('Search workspace'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Preview replacements'));
      await tester.pumpAndSettle();
      expect(find.text('Replace preview'), findsOneWidget);
      await tester.tap(find.text('Select all loaded'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Preview selected replacements'));
      await tester.tap(find.text('Preview selected replacements'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Preview is incomplete; no files written'),
        findsOneWidget,
      );
      expect(
        find.text('Search snapshot changed. Search again.'),
        findsOneWidget,
      );
      expect(find.text('0 changes in 0 verified files'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'cancel preview rejects late file and does not read remaining files',
    (tester) async {
      const text = 'needle';
      final pending = Completer<MobileWorkspaceTextPreview>();
      final reads = <String>[];
      await tester.pumpWidget(
        MaterialApp(
          home: WorkspaceReplacePreviewScreen(
            hits: [hit('a', text, 1, 1), hit('b', text, 1, 1)],
            partialSearch: false,
            read: (path) {
              reads.add(path);
              return pending.future;
            },
          ),
        ),
      );
      await tester.tap(find.text('Select all loaded'));
      await tester.pump();
      await tester.tap(find.text('Preview selected replacements'));
      await tester.pump();
      expect(reads, ['a']);
      await tester.tap(find.text('Cancel preview'));
      await tester.pump();
      pending.complete(snapshot('a', text));
      await tester.pumpAndSettle();
      expect(reads, ['a']);
      expect(find.text('Preview selected replacements'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('workspace-replace-preview-count')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  test(
    'guarded apply skips no-ops and conflicts, preserves reviewed bytes',
    () async {
      const text = 'needle\r\n';
      final preview = MobileWorkspaceReplacePreview(
        files: [
          for (final path in ['a', 'b', 'c'])
            planMobileWorkspaceReplacement(
              snapshot(path, text, bom: path == 'a'),
              [hit(path, text, 1, 1)],
              'updated',
            ),
          planMobileWorkspaceReplacement(snapshot('same', text), [
            hit('same', text, 1, 1),
          ], 'needle'),
        ],
        issues: const [MobileWorkspaceReplaceFileIssue('bad', 'stale')],
        selectedMatches: 5,
      );
      final writes = <String>[];
      final disk = <String, String>{
        'a': '\ufeff$text',
        'b': 'edited elsewhere',
        'c': text,
      };
      final outcomes = await applyMobileWorkspaceReplacement(
        preview: preview,
        shouldContinue: () => true,
        write: (file) async {
          writes.add(file.relativePath);
          if (sha(disk[file.relativePath]!) != file.expectedSha256) {
            throw const MobileRuntimeConflictException(
              code: 'mobile_workspace_file_changed',
              message: 'changed',
            );
          }
          disk[file.relativePath] = file.newText;
          return ack(file);
        },
      );
      expect(writes, ['a', 'b', 'c']);
      expect(outcomes.map((o) => o.status), [
        MobileReplaceWriteStatus.saved,
        MobileReplaceWriteStatus.conflict,
        MobileReplaceWriteStatus.saved,
      ]);
      expect(disk, {
        'a': '\ufeffupdated\r\n',
        'b': 'edited elsewhere',
        'c': 'updated\r\n',
      });
    },
  );

  test(
    'uncertain acknowledgement stops remaining writes without retry',
    () async {
      const text = 'needle';
      final preview = MobileWorkspaceReplacePreview(
        files: [
          for (final path in ['a', 'b', 'c'])
            planMobileWorkspaceReplacement(snapshot(path, text), [
              hit(path, text, 1, 1),
            ], 'x'),
        ],
        issues: const [],
        selectedMatches: 3,
      );
      final writes = <String>[];
      final outcomes = await applyMobileWorkspaceReplacement(
        preview: preview,
        shouldContinue: () => true,
        write: (file) async {
          writes.add(file.relativePath);
          if (file.relativePath == 'b') throw TimeoutException('response lost');
          return ack(file);
        },
      );
      expect(writes, ['a', 'b']);
      expect(outcomes.map((o) => o.status), [
        MobileReplaceWriteStatus.saved,
        MobileReplaceWriteStatus.unconfirmed,
        MobileReplaceWriteStatus.notAttempted,
      ]);
    },
  );

  test('mismatched write acknowledgement stops dispatch', () async {
    const text = 'needle';
    final preview = MobileWorkspaceReplacePreview(
      files: [
        for (final path in ['a', 'b'])
          planMobileWorkspaceReplacement(snapshot(path, text), [
            hit(path, text, 1, 1),
          ], 'x'),
      ],
      issues: const [],
      selectedMatches: 2,
    );
    final writes = <String>[];
    final outcomes = await applyMobileWorkspaceReplacement(
      preview: preview,
      shouldContinue: () => true,
      write: (file) async {
        writes.add(file.relativePath);
        return MobileWorkspaceTextSaveResult(
          relativePath: file.relativePath,
          sha256: sha('wrong'),
          sizeBytes: file.newBytes,
        );
      },
    );
    expect(writes, ['a']);
    expect(outcomes.map((o) => o.status), [
      MobileReplaceWriteStatus.unconfirmed,
      MobileReplaceWriteStatus.notAttempted,
    ]);
  });

  testWidgets(
    'confirmed apply cancels only pending files, reports completed write',
    (tester) async {
      const text = 'needle';
      final pending = Completer<MobileWorkspaceTextSaveResult>();
      final writes = <String>[];
      await tester.pumpWidget(
        MaterialApp(
          home: WorkspaceReplacePreviewScreen(
            hits: [hit('a', text, 1, 1), hit('b', text, 1, 1)],
            partialSearch: false,
            read: (path) async => snapshot(path, text),
            write: (file) {
              writes.add(file.relativePath);
              expect(file.expectedSha256, sha(text));
              expect(file.newText, 'x');
              return pending.future;
            },
          ),
        ),
      );
      await tester.enterText(
        find.byKey(const ValueKey('workspace-replace-literal')),
        'x',
      );
      await tester.tap(find.text('Select all loaded'));
      await tester.pump();
      await tester.ensureVisible(find.text('Preview selected replacements'));
      await tester.tap(find.text('Preview selected replacements'));
      await tester.pumpAndSettle();
      expect(writes, isEmpty);
      await tester.tap(find.text('Apply verified replacements'));
      await tester.pumpAndSettle();
      expect(writes, isEmpty);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(writes, isEmpty);
      await tester.tap(find.text('Apply verified replacements'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Apply'));
      await tester.pump();
      expect(writes, ['a']);
      await tester.tap(find.text('Cancel remaining writes'));
      await tester.pump();
      pending.complete(
        MobileWorkspaceTextSaveResult(
          relativePath: 'a',
          sha256: sha('x'),
          sizeBytes: 1,
        ),
      );
      await tester.pumpAndSettle();
      expect(writes, ['a']);
      expect(
        find.textContaining(
          '1 saved · 0 conflicts · 0 unconfirmed · 1 not attempted',
        ),
        findsOneWidget,
      );
      expect(find.text('Apply verified replacements'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );
}
