import 'dart:async';

import 'package:alera/src/features/workbench/application/mcp_pdf_text_cache.dart';
import 'package:alera/src/features/workbench/application/mcp_editor_snapshot.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('batch search reaches page 257 with exact forward coverage', () async {
    final cache = McpPdfTextCache();
    final doc = Object();
    final loaded = <int>[];
    var cursor = 'start';
    Map<String, Object?>? hit;
    for (var i = 0; i < 300; i++) {
      final batch = (await cache.searchBatch(document: doc, pageCount: 300,
          query: '正文😀 NEEDLE', cursor: cursor, isCurrent: () => true,
          loadPage: (index) async {
            loaded.add(index);
            return index == 256 ? 'first line\n正文😀 needle' : 'unmatched';
          }))!;
      expect(batch['scannedPages'], inInclusiveRange(1, 16));
      if (batch['found'] == true) { hit = batch; break; }
      cursor = batch['nextPdfCursor'] as String;
    }
    expect(hit?['pageNumber'], 257);
    expect(hit?['line'], 2);
    expect(hit?['column'], 1);
    expect(hit?['nextPdfCursor'], isNull);
    expect(loaded, List.generate(257, (i) => i));
  });

  test('full miss terminates only after all pages and stale cursor fails', () async {
    final cache = McpPdfTextCache();
    final doc = Object();
    var cursor = 'start';
    var scanned = 0;
    String? firstCursor;
    for (var i = 0; i < 133; i++) {
      final batch = (await cache.searchBatch(document: doc, pageCount: 133,
          query: 'absent', cursor: cursor, isCurrent: () => true,
          loadPage: (_) async => ''))!;
      expect(batch['found'], false);
      scanned += batch['scannedPages'] as int;
      final next = batch['nextPdfCursor'] as String?;
      if (next == null) break;
      firstCursor ??= next;
      cursor = next;
    }
    expect(scanned, 133);
    expect(firstCursor, isNotNull);
    cache.reset();
    expect(await cache.searchBatch(document: doc, pageCount: 133,
        query: 'absent', cursor: firstCursor!, isCurrent: () => true,
        loadPage: (_) async => throw StateError('stale cursor must not read')), isNull);
  });

  test('search batch rejects failure, stale document and oversized work without skipping', () async {
    final cache = McpPdfTextCache();
    final doc = Object();
    Future<Map<String, Object?>?> run(String cursor, Future<String?> Function(int) load) =>
        cache.searchBatch(document: doc, pageCount: 50, query: 'needle', cursor: cursor,
            isCurrent: () => true, loadPage: load);
    expect(await run('start', (_) async => null), isNull);
    final first = (await run('start', (_) async => 'x' * McpPdfTextCache.maxChars))!;
    expect(first['scannedPages'], 1);
    final cursor = first['nextPdfCursor'] as String;
    expect(cursor, endsWith(':2'));
    final pending = Completer<String?>();
    final stale = run(cursor, (_) => pending.future);
    cache.reset();
    pending.complete('needle');
    expect(await stale, isNull);
  });

  test('lazy PDF projection shares pending and completed requests', () async {
    final cache = McpPdfTextCache();
    final document = Object();
    final pending = Completer<String?>();
    var loads = 0;
    Future<String?> prepare() => cache.prepare(
      document: document,
      pageCount: 2,
      loadPage: (index) async {
        loads++;
        if (index == 0) return pending.future;
        return 'second page 編譯😀 needle';
      },
      isCurrent: () => true,
    );
    expect(cache.textFor(document), isNull);
    final a = prepare();
    final b = prepare();
    expect(identical(a, b), isTrue);
    expect(loads, 1);
    pending.complete('first page');
    final text = (await a)!;
    expect(await b, text);
    expect(text, contains('2 of 2 pages'));
    expect(text, contains('--- PDF page 2 ---'));
    final hit = inspectMcpEditorText(
      text: text,
      dirty: false,
      action: 'search_editor_tab',
      arguments: {'query': '編譯😀 needle'},
    );
    expect(hit?['found'], isTrue);
    expect(cache.textFor(document), text);
    expect(await prepare(), text);
    expect(loads, 2, reason: 'warm read must not re-extract pages');
  });

  test(
    'late extraction cannot publish after document replacement or closure',
    () async {
      final cache = McpPdfTextCache();
      final old = Object();
      final current = Object();
      final pending = Completer<String?>();
      final stale = cache.prepare(
        document: old,
        pageCount: 2,
        loadPage: (_) => pending.future,
        isCurrent: () => true,
      );
      cache.reset();
      final fresh = await cache.prepare(
        document: current,
        pageCount: 1,
        loadPage: (_) async => 'current PDF',
        isCurrent: () => true,
      );
      pending.complete('old secret');
      expect(await stale, isNull);
      expect(cache.textFor(old), isNull);
      expect(cache.textFor(current), fresh);
      expect(fresh, isNot(contains('old secret')));
      cache.reset();
      expect(cache.textFor(current), isNull);
    },
  );

  test('projection reports page and character bounds and empty text', () async {
    final cache = McpPdfTextCache();
    var loads = 0;
    final doc = Object();
    final text = (await cache.prepare(
      document: doc,
      pageCount: 500,
      loadPage: (index) async {
        loads++;
        return index == 0 ? '' : 'page $index';
      },
      isCurrent: () => true,
    ))!;
    expect(loads, McpPdfTextCache.maxPages);
    expect(text, contains('128 of 500 pages'));
    expect(text, contains('[No extractable text]'));
    expect(text, contains('later pages not included'));
    final big = Object();
    final bounded = (await cache.prepare(
      document: big,
      pageCount: 3,
      loadPage: (index) async =>
          index == 0 ? 'included' : '😀' * (McpPdfTextCache.maxChars ~/ 2),
      isCurrent: () => true,
    ))!;
    expect(bounded.length, lessThanOrEqualTo(McpPdfTextCache.maxChars));
    expect(bounded, contains('1 of 3 pages'));
    expect(bounded, isNot(contains('--- PDF page 2 ---')));
  });

  test(
    'unloaded page and extraction failure are not cached as negative results',
    () async {
      final cache = McpPdfTextCache();
      final doc = Object();
      final unavailable = await cache.prepare(
        document: doc,
        pageCount: 1,
        loadPage: (_) async => null,
        isCurrent: () => true,
      );
      expect(unavailable, isNull);
      expect(cache.textFor(doc), isNull);
      final failure = await cache.prepare(
        document: doc,
        pageCount: 1,
        loadPage: (_) async => throw StateError('unavailable'),
        isCurrent: () => true,
      );
      expect(failure, isNull);
      expect(cache.textFor(doc), isNull);
      expect(
        await cache.prepare(
          document: doc,
          pageCount: 1,
          loadPage: (_) async => 'loaded after retry',
          isCurrent: () => true,
        ),
        contains('loaded after retry'),
      );
    },
  );
}
