import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_search.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_text_find_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'literal, case-aware matches preserve offsets and CRLF line numbers',
    () {
      const text = 'A.b\r\n\n😀a.b A.B\n[a.b]';
      final all = searchMobileWorkspaceText(text, 'a.b');
      expect(all.hits.map((hit) => hit.lineNumber), [1, 3, 3, 4]);
      expect(all.hits.map((hit) => hit.column), [1, 3, 7, 2]);
      expect(all.hits.map((hit) => text.substring(hit.start, hit.end)), [
        'A.b',
        'a.b',
        'A.B',
        'a.b',
      ]);
      expect(all.hits.first.lineEnd, 3);
      final exact = searchMobileWorkspaceText(text, 'a.b', caseSensitive: true);
      expect(exact.hits.map((hit) => hit.lineNumber), [3, 4]);
      expect(searchMobileWorkspaceText('axb', 'a.b').hits, isEmpty);
      expect(searchMobileWorkspaceText('x  y', '  ').hits.single.column, 2);
    },
  );

  test('search cap and invalid queries are deterministic', () {
    final text = List.filled(5001, 'x').join();
    final capped = searchMobileWorkspaceText(text, 'x');
    expect(capped.hits.length, maxMobileWorkspaceTextSearchMatches);
    expect(capped.limited, isTrue);
    expect(searchMobileWorkspaceText(text.substring(1), 'x').limited, isFalse);
    for (final query in ['', 'a\nb', 'a\rb', List.filled(257, 'x').join()]) {
      expect(searchMobileWorkspaceText(text, query).hits, isEmpty);
      expect(isValidMobileWorkspaceTextQuery(query), isFalse);
    }
  });

  test('long-line excerpts keep the exact match and avoid broken emoji', () {
    const text = 'start😀X😀end';
    final hit = searchMobileWorkspaceText(text, 'X').hits.single;
    final excerpt = mobileWorkspaceTextExcerpt(text, hit, contextLength: 1);
    expect(excerpt.before, '😀');
    expect(excerpt.matched, 'X');
    expect(excerpt.after, '😀');
    expect(excerpt.leadingOmitted, isTrue);
    expect(excerpt.trailingOmitted, isTrue);
    final long =
        '${List.filled(200000, 'q').join()}needle${List.filled(200000, 'z').join()}';
    final longHit = searchMobileWorkspaceText(long, 'needle').hits.single;
    expect(longHit.column, 200001);
    final snippet = mobileWorkspaceTextExcerpt(long, longHit);
    expect(snippet.before.length, 80);
    expect(snippet.matched, 'needle');
    expect(snippet.after.length, 80);
  });

  testWidgets('file find navigates matches, toggles case and opens context', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: MobileWorkspaceTextFindScreen(
          relativePath: 'src/demo.txt',
          text: 'First Foo\nfoo again\nFOO final',
          truncated: true,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.text('Search covers only the first 512 KiB of this file.'),
      findsOneWidget,
    );
    await tester.enterText(find.byType(EditableText).first, 'foo');
    await tester.pumpAndSettle();
    expect(find.text('1 / 3'), findsOneWidget);
    await tester.tap(find.byTooltip('Next match'));
    await tester.pumpAndSettle();
    expect(find.text('2 / 3'), findsOneWidget);
    await tester.tap(find.byTooltip('Previous match'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Previous match'));
    await tester.pumpAndSettle();
    expect(find.text('3 / 3'), findsOneWidget);
    await tester.tap(find.byTooltip('Match case'));
    await tester.pumpAndSettle();
    expect(find.text('1 / 1'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('file-find-hit-0')));
    await tester.pumpAndSettle();
    expect(find.text('Line 2, column 1'), findsOneWidget);
    expect(find.text('Copy line'), findsOneWidget);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(EditableText).first, 'absent');
    await tester.pumpAndSettle();
    expect(find.text('No matches'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
