import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/domain/syntax_line.dart';
import 'package:alera_web/src/features/workbench/domain/workspace_text_format.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('saving restores what a browser text field changes', () {
    final windows = WorkspaceTextFormat.of('a\r\nb\r\n', totalBytes: 9)!;
    expect((windows.lineBreak, windows.byteOrderMark), ('\r\n', true));
    expect(windows.encode('a\nb\nc'), '\uFEFFa\r\nb\r\nc');

    final unix = WorkspaceTextFormat.of('a\nb', totalBytes: 3)!;
    expect(unix.encode('a\nb'), 'a\nb');
    // Bytes are counted, not characters.
    expect(
      WorkspaceTextFormat.of('\u4e2d', totalBytes: 3)!.byteOrderMark,
      isFalse,
    );
  });

  test('a file with mixed line breaks is not editable', () {
    expect(WorkspaceTextFormat.of('a\r\nb\n', totalBytes: 5), isNull);
  });

  test('a line keeps all of its text around the colored parts', () {
    const text = 'if x\n/* a\nb */ y';
    const tokens = [
      (start: 0, end: 2, kind: MobileSyntaxKind.keyword, scope: 'keyword'),
      (start: 5, end: 14, kind: MobileSyntaxKind.comment, scope: 'comment'),
    ];
    expect(syntaxLine(text, 0, 4, tokens), [
      ('if', MobileSyntaxKind.keyword),
      (' x', null),
    ]);
    // One comment colors both of the lines it spans.
    expect(syntaxLine(text, 5, 9, tokens), [
      ('/* a', MobileSyntaxKind.comment),
    ]);
    expect(syntaxLine(text, 10, 16, tokens), [
      ('b */', MobileSyntaxKind.comment),
      (' y', null),
    ]);
    expect(syntaxLine(text, 4, 4, tokens), isEmpty);
  });
}
