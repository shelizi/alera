import 'package:alera/src/features/workbench/domain/web_preview_target.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  // The same cases as in rust/alera-core/src/web_preview.rs.
  test('a payload is read and written the same way', () {
    for (final payload in <Map<String, Object?>>[
      {'source': 'file', 'value': 'site/index.html'},
      {'source': 'url', 'value': 'https://alera.test/a?b=c#d'},
    ]) {
      expect(WebPreviewTarget.fromPayload(payload)?.payload, payload);
    }
    expect(
      WebPreviewTarget.fromPayload({
        'source': 'file',
        'value': r'a\b.HTM',
        'pinned': true,
      })?.payload,
      {'source': 'file', 'value': 'a/b.HTM'},
    );
  });

  test('targets are compared by their address and name their tab', () {
    final page = WebPreviewTarget.file('site/index.html')!;
    expect(page, WebPreviewTarget.file(r'site\index.html'));
    expect(page.hashCode, WebPreviewTarget.file('site/index.html').hashCode);
    expect(page, isNot(WebPreviewTarget.file('site/other.html')));
    expect(page.title, 'index.html');

    final address = WebPreviewTarget.url('http://localhost:3000/')!;
    expect(address, WebPreviewTarget.url(' http://localhost:3000/ '));
    expect(
      address.hashCode,
      WebPreviewTarget.url('http://localhost:3000/').hashCode,
    );
    expect(address, isNot(WebPreviewTarget.url('http://localhost:3001/')));
    expect(address, isNot(page));
    expect(address.title, 'localhost:3000');
    expect(WebPreviewTarget.url('https://alera.dev/a')?.title, 'alera.dev');
  });

  test('only pages and workspace files are taken', () {
    for (final value in [
      'file:///etc/passwd',
      'javascript:alert(1)',
      'data:text/html,x',
      'https://',
      'https://:80/',
      'https://bank.test@evil.test/',
      r'https:\\evil.test',
      'https://a.test/a b',
      'alera.test',
    ]) {
      expect(WebPreviewTarget.url(value), isNull, reason: value);
    }
    for (final value in [
      '',
      '/a.html',
      '../a.html',
      'a/../../b.html',
      'C:/a.html',
      'C:a.html',
      'a/.. /b.html',
      'a.txt',
    ]) {
      expect(WebPreviewTarget.file(value), isNull, reason: value);
    }
    expect(WebPreviewTarget.fromPayload(const {}), isNull);
    expect(
      WebPreviewTarget.fromPayload({'source': 'text', 'value': 'a.html'}),
      isNull,
    );
  });

  test('a typed address gets the scheme it lacks', () {
    String? typed(String value) => WebPreviewTarget.typed(value)?.value;
    expect(typed(' localhost:3000/a '), 'http://localhost:3000/a');
    expect(typed('127.0.0.1:8080'), 'http://127.0.0.1:8080');
    expect(typed('alera.dev/docs'), 'https://alera.dev/docs');
    expect(typed('http://alera.dev'), 'http://alera.dev');
    expect(typed('file:///a.html'), isNull);
    expect(typed('two words'), isNull);
    expect(typed('javascript:alert(1)'), isNull);
    expect(typed(''), isNull);
  });

  test('a tab with something else in it has no target', () {
    WorkspaceTabRecord tab(Map<String, Object?> payload) => WorkspaceTabRecord(
      id: 'tab',
      workspaceId: 'workspace',
      kind: .webPreview,
      title: 'Preview',
      createdAt: .utc(2026),
      updatedAt: .utc(2026),
      payload: payload,
    );
    final page = tab({'source': 'url', 'value': 'http://localhost:3000/'});
    expect(page.webPreviewTarget?.title, 'localhost:3000');
    expect(page.isFilePreviewSlot, isFalse);
    expect(WorkspaceTabRecord.fromJson(page.toMap()), page);
    expect(
      tab({'source': 'file', 'value': '../x.html'}).webPreviewTarget,
      null,
    );
  });
}
