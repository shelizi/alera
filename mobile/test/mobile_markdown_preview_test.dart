import 'package:alera_mobile/src/features/workbench/application/mobile_markdown_preview.dart';
import 'package:test/test.dart';

void main() {
  test('classifies Markdown headings, quotes, lists and fenced source', () {
    final lines = parsePassiveMarkdown(
      '# Hello\n- a\n> quote\n```dart\n# stays code\n```\nbody',
    );
    expect(lines[0].kind, MobileMarkdownLineKind.heading);
    expect(lines[0].text, 'Hello');
    expect(lines[0].level, 1);
    expect(lines[1].kind, MobileMarkdownLineKind.list);
    expect(lines[2].kind, MobileMarkdownLineKind.quote);
    expect(lines[4].kind, MobileMarkdownLineKind.code);
    expect(lines.last.kind, MobileMarkdownLineKind.normal);
    expect(lines.last.text, 'body');
  });

  test('saved heading anchors use Classic slugs and skip code fences', () {
    final lines = parsePassiveMarkdown(
      '# Title\r\n~~~~text\r\n## **中文 Setup**\r\n```\r\n'
      '## 中文 Setup\r\n~~~~\r\n## **中文 Setup** ###\r\n',
    );
    expect(lines[2].kind, MobileMarkdownLineKind.code);
    expect(lines[4].kind, MobileMarkdownLineKind.code);
    expect(mobileMarkdownHeadingIndex(lines, '中文-setup'), 6);
    expect(lines[6].text, '**中文 Setup**');
    expect(mobileMarkdownHeadingSlug('A -- B!'), 'a-b');
    expect(mobileMarkdownHeadingIndex(lines, 'unknown'), isNull);
  });

  test('only matching Markdown extensions enable passive preview', () {
    expect(isMarkdownWorkspaceFile('docs/README.MD'), isTrue);
    expect(isMarkdownWorkspaceFile('README.markdown'), isTrue);
    expect(isMarkdownWorkspaceFile('main.dart'), isFalse);
    expect(isMarkdownWorkspaceFile('secrets.md.tmp'), isFalse);
  });
}
