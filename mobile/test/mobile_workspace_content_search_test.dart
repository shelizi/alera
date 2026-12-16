import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_content_location.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_content_location_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_content_search_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:crypto/crypto.dart' as crypto;
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

String hash(String text) => crypto.sha256.convert(utf8.encode(text)).toString();

MobileWorkspaceContentHit hitFor(String text, {int line = 2, int column = 3}) =>
    MobileWorkspaceContentHit(
      relativePath: 'src/main.txt',
      line: line,
      column: column,
      matched: 'needle',
      before: '😀',
      after: ' tail',
      textSha256: hash(text),
    );

MobileWorkspaceTextPreview previewFor(String text, {bool truncated = false}) =>
    MobileWorkspaceTextPreview(
      relativePath: 'src/main.txt',
      text: text,
      isText: true,
      totalBytes: utf8.encode(text).length,
      truncated: truncated,
      mimeType: 'text/plain',
      originalSha256: hash(text),
    );

void main() {
  testWidgets(
    'changing locale preserves search query, loaded hits and request count',
    (tester) async {
      final locale = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(locale.dispose);
      final hit = hitFor('first\n😀needle tail');
      var requests = 0;
      final screen = WorkspaceContentSearchScreen(
        search: (query, caseSensitive) async {
          requests++;
          expect(query, 'needle');
          return MobileWorkspaceContentSearchResult(
            items: [hit],
            scannedFiles: 3,
            skippedFiles: 1,
            limited: false,
          );
        },
        openHit: (_) async {},
        quickOpen: () async {},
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
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'needle');
      await tester.pump();
      await tester.tap(find.byTooltip('Search workspace'));
      await tester.pumpAndSettle();
      expect(requests, 1);
      expect(find.text('Line 2 · Column 3'), findsOneWidget);
      locale.value = const Locale('zh', 'TW');
      await tester.pumpAndSettle();
      expect(find.text('在工作區搜尋'), findsOneWidget);
      expect(find.text('第 2 行 · 第 3 欄'), findsOneWidget);
      expect(find.textContaining('已搜尋 3 個文字檔'), findsOneWidget);
      expect(find.text('src/main.txt'), findsOneWidget);
      expect(
        tester.widget<TextField>(find.byType(TextField)).controller!.text,
        'needle',
      );
      locale.value = const Locale('ja', 'JP');
      await tester.pumpAndSettle();
      expect(find.text('ワークスペース内を検索'), findsOneWidget);
      expect(find.text('2 行 · 3 列'), findsOneWidget);
      expect(requests, 1);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    },
  );

  test('UTF-16 exact match selection and stale snapshot guard', () {
    const text = 'first\r\n😀needle tail\r\nlast';
    final hit = hitFor(text);
    final location = locateMobileWorkspaceContentHit(previewFor(text), hit);
    expect(location, const TextSelection(baseOffset: 9, extentOffset: 15));
    expect(text.substring(location!.start, location.end), 'needle');
    expect(locateMobileWorkspaceContentHit(previewFor('$text!'), hit), isNull);
    expect(
      locateMobileWorkspaceContentHit(previewFor(text, truncated: true), hit),
      isNull,
    );
    expect(
      locateMobileWorkspaceContentHit(
        previewFor(text),
        hitFor(text, column: 2),
      ),
      isNull,
    );
  });

  test('response validation rejects unsafe path and malformed offsets', () {
    final json = <String, Object?>{
      'relativePath': 'src/main.txt',
      'line': 2,
      'column': 3,
      'matched': 'needle',
      'before': '',
      'after': '',
      'textSha256': 'a' * 64,
    };
    expect(MobileWorkspaceContentHit.fromJson(json).line, 2);
    for (final path in [
      '../secret',
      '/absolute',
      '.git/config',
      r'C:\secret',
    ]) {
      expect(
        () =>
            MobileWorkspaceContentHit.fromJson({...json, 'relativePath': path}),
        throwsFormatException,
      );
    }
    expect(
      () => MobileWorkspaceContentHit.fromJson({...json, 'column': 0}),
      throwsFormatException,
    );
    expect(
      () => MobileWorkspaceContentSearchResult.fromJson({
        'items': List.filled(201, json),
        'scannedFiles': 1,
        'skippedFiles': 0,
        'limited': true,
      }),
      throwsFormatException,
    );
  });

  testWidgets(
    'search submits explicitly, rejects stale results and opens exact hit',
    (tester) async {
      final requests = <(String, bool)>[];
      final responses = <Completer<MobileWorkspaceContentSearchResult>>[];
      final opened = <MobileWorkspaceContentHit>[];
      var quickOpens = 0;
      final hit = hitFor('first\r\n😀needle tail');
      MobileWorkspaceContentSearchResult result() =>
          MobileWorkspaceContentSearchResult(
            items: [hit],
            scannedFiles: 3,
            skippedFiles: 1,
            limited: true,
          );
      await tester.pumpWidget(
        MaterialApp(
          home: WorkspaceContentSearchScreen(
            search: (query, caseSensitive) {
              requests.add((query, caseSensitive));
              final response = Completer<MobileWorkspaceContentSearchResult>();
              responses.add(response);
              return response.future;
            },
            openHit: (value) async => opened.add(value),
            quickOpen: () async {
              quickOpens++;
            },
          ),
        ),
      );
      final field = find.byType(TextField);
      await tester.enterText(field, 'old');
      await tester.pump();
      expect(requests, isEmpty);
      await tester.tap(find.byTooltip('Search workspace'));
      await tester.pump();
      expect(requests, [('old', false)]);
      await tester.enterText(field, 'needle');
      await tester.pump();
      responses.first.complete(result());
      await tester.pumpAndSettle();
      expect(find.text('src/main.txt'), findsNothing);
      await tester.tap(find.byTooltip('Match case'));
      await tester.pump();
      await tester.tap(find.byTooltip('Search workspace'));
      await tester.pump();
      expect(requests.last, ('needle', true));
      responses.last.complete(result());
      await tester.pumpAndSettle();
      expect(find.text('src/main.txt'), findsOneWidget);
      expect(find.text('Line 2 · Column 3'), findsOneWidget);
      expect(find.textContaining('Search limit reached'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('workspace-content-hit-0')));
      await tester.pumpAndSettle();
      expect(opened.single, same(hit));
      await tester.tap(find.byTooltip('Quick Open File'));
      await tester.pumpAndSettle();
      expect(quickOpens, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'verified location is visible immediately, can edit or open file',
    (tester) async {
      final text = '${'line\n' * 179}😀needle tail\n${'line\n' * 20}';
      final hit = hitFor(text, line: 180);
      TextSelection? selected;
      var opened = false;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: MobileWorkspaceContentLocationView(
              preview: previewFor(text),
              hit: hit,
              openFile: () => opened = true,
              editSelection: (value) => selected = value,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final row = find.byKey(const ValueKey('workspace-search-located-line'));
      expect(row, findsOneWidget);
      expect(
        tester.getRect(row).overlaps(const Rect.fromLTWH(0, 0, 800, 600)),
        isTrue,
      );
      await tester.tap(find.byTooltip('Edit at match'));
      expect(text.substring(selected!.start, selected!.end), 'needle');
      await tester.tap(find.byTooltip('Open full file'));
      expect(opened, isTrue);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('changed content exposes only current-file fallback', (
    tester,
  ) async {
    const text = 'first\r\n😀needle tail';
    var opened = false;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: MobileWorkspaceContentLocationView(
            preview: previewFor('$text!'),
            hit: hitFor(text),
            openFile: () => opened = true,
            editSelection: (_) => fail('stale match must not be editable'),
          ),
        ),
      ),
    );
    expect(find.textContaining('no longer matches'), findsOneWidget);
    expect(find.byTooltip('Edit at match'), findsNothing);
    await tester.tap(find.text('Open current file'));
    expect(opened, isTrue);
  });

  testWidgets('editor opens at verified selection and scrolls to match', (
    tester,
  ) async {
    final text = '${'line\n' * 179}😀needle tail\n';
    final start = text.indexOf('needle');
    final selection = TextSelection(baseOffset: start, extentOffset: start + 6);
    await tester.pumpWidget(
      ProviderScope(
        child: MaterialApp(
          home: WorkspaceTextEditorScreen(
            hostId: 'host',
            workspaceId: 'workspace',
            relativePath: 'src/main.txt',
            originalText: text,
            originalSha256: hash(text),
            initialSelection: selection,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final field = tester.widget<TextField>(
      find.byKey(const ValueKey('workspace-text-editor')),
    );
    expect(field.controller!.selection, selection);
    expect(field.scrollController!.offset, greaterThan(0));
    expect(field.controller!.text, text);
    expect(tester.takeException(), isNull);
  });
}
