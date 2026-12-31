import 'package:alera_management_ui/src/management_message_rows.dart';
import 'package:alera_management_ui/src/management_web_links.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

String marked(String words) => [
  for (final (piece, isAddress) in managementWebAddresses(words))
    isAddress ? '[$piece]' : piece,
].join();

/// Words that can be selected are drawn by an editable, which
/// `find.textRange` does not search.
Future<void> tapWords(WidgetTester tester, String words) async {
  final editable = tester.state<EditableTextState>(find.byType(EditableText));
  final start = editable.textEditingValue.text.indexOf(words);
  expect(start, isNot(-1));
  final box = editable.renderEditable
      .getBoxesForSelection(
        TextSelection(baseOffset: start, extentOffset: start + words.length),
      )
      .first;
  await tester.tapAt(
    editable.renderEditable.localToGlobal(box.toRect().center),
  );
}

void main() {
  test('an address ends where the words around it begin', () {
    for (final (words, expected) in [
      ('網址：https://a.test/b/c', '網址：[https://a.test/b/c]'),
      ('看https://a.test/b。好', '看[https://a.test/b]。好'),
      (
        'https://a.test/b，https://c.test',
        '[https://a.test/b]，[https://c.test]',
      ),
      ('「https://a.test」', '「[https://a.test]」'),
      ('https://a.test/b的內容', '[https://a.test/b]的內容'),
      ('https://a.test/b　後面', '[https://a.test/b]　後面'),
      ('https://a.test/b😀', '[https://a.test/b]😀'),
      ('See https://a.test/b.', 'See [https://a.test/b].'),
      ('(https://a.test/b).', '([https://a.test/b]).'),
      ('https://a.test/b_(c) d', '[https://a.test/b_(c)] d'),
      ('https://a.test/b(說明)', '[https://a.test/b](說明)'),
      ('"https://a.test/b"', '"[https://a.test/b]"'),
      ('http://[::1]:8080/x', '[http://[::1]:8080/x]'),
      (
        'HTTP://localhost:3000/?a=1&b=2#c',
        '[HTTP://localhost:3000/?a=1&b=2#c]',
      ),
      ('https://a.test/a%20b', '[https://a.test/a%20b]'),
      ('https://a.test/Köln', '[https://a.test/Köln]'),
      ('a\nhttps://a.test\nb', 'a\n[https://a.test]\nb'),
    ]) {
      expect(marked(words), expected);
    }
  });

  test('other words are no address', () {
    for (final words in [
      '',
      'https://',
      'https://。',
      'https://...',
      'xhttps://a.test',
      'ftp://a.test',
      'file:///etc/passwd',
      'javascript:alert(1)',
      'www.a.test',
      'me@a.test',
      'https://bank.test@evil.test/',
    ]) {
      expect(marked(words), words);
    }
  });

  testWidgets('an address in an own message opens, also when it is folded', (
    tester,
  ) async {
    const text = '請看https://a.test/b。謝謝';
    final opened = <String>[];
    Widget bubble(String text, {bool offered = true}) {
      final child = Scaffold(
        body: ManagementUserBubble(text: text, touch: true, onExpanded: (_) {}),
      );
      return MaterialApp(
        home: offered
            ? ManagementWebLinks(
                onOpen: (address, _) => opened.add(address),
                child: child,
              )
            : child,
      );
    }

    for (final words in [text, '$text${'\nmore' * 20}']) {
      opened.clear();
      await tester.pumpWidget(bubble(words));
      await tapWords(tester, 'a.test/b');
      await tester.pumpAndSettle();
      expect(opened, ['https://a.test/b']);
      await tapWords(tester, '謝謝');
      await tester.pumpAndSettle();
      expect(opened, hasLength(1));
      // Holding it selects words, as before.
      final editable = tester.state<EditableTextState>(
        find.byType(EditableText),
      );
      await tester.longPressAt(
        tester.getTopLeft(find.byType(EditableText)) + const Offset(40, 8),
      );
      await tester.pumpAndSettle();
      expect(opened, hasLength(1));
      expect(editable.textEditingValue.selection.isCollapsed, isFalse);
    }

    opened.clear();
    await tester.pumpWidget(bubble(text, offered: false));
    expect(find.text(text), findsOneWidget);
    await tapWords(tester, 'a.test/b');
    expect(opened, isEmpty);
  });
}
