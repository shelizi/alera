import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera/src/features/workbench/application/mcp_unmounted_pdf.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  late Directory root;
  late File file;
  late Workspace workspace;
  late WorkspaceTabRecord tab;
  late WorkspaceFileService files;
  late List<int> loaded;
  late int opens;
  late int closes;
  late bool live;
  late Future<String?> Function(int) load;

  setUp(() async {
    root = await Directory.systemTemp.createTemp('alera-mcp-pdf-');
    file = await File(p.join(root.path, 'guide.pdf')).writeAsString('pdf fixture A');
    final now = DateTime(2026);
    workspace = Workspace(id: 'w', projectId: 'p', name: 'workspace', path: root.path,
        createdAt: now, updatedAt: now, kind: .main, status: .active);
    tab = WorkspaceTabRecord(id: 'pdf', workspaceId: 'w', kind: .pdf, title: 'guide.pdf',
        createdAt: now, updatedAt: now, payload: const {workspaceTabFilePathPayloadKey: 'guide.pdf'});
    files = WorkspaceFileService();
    loaded = [];
    opens = 0;
    closes = 0;
    live = true;
    load = (index) async => index == 256 ? '正文😀 needle' : 'unmatched';
  });
  tearDown(() async {
    files.dispose();
    await root.delete(recursive: true);
  });

  Future<McpHeadlessPdfDocument> open(Uint8List bytes) async {
    expect(bytes, isNotEmpty);
    opens++;
    return (pageCount: 300, loadPage: (index) async {
      loaded.add(index);
      return load(index);
    }, dispose: () async { closes++; });
  }

  Future<Map<String, Object?>?> search(String cursor, {String query = 'needle', String window = 'one'}) =>
      inspectUnmountedPdf(workspace: workspace, tab: tab, files: files,
          windowId: window, action: 'search_editor_tab',
          arguments: {'query': query, 'pdfCursor': cursor}, isCurrent: () => live,
          openDocument: open);

  test('headless PDF traverses past page 128 without retaining a native document', () async {
    var cursor = 'start';
    Map<String, Object?>? hit;
    for (var i = 0; i < 300; i++) {
      final batch = (await search(cursor))!;
      expect(closes, opens);
      expect(batch['scannedPages'], inInclusiveRange(1, 16));
      if (batch['found'] == true) { hit = batch; break; }
      cursor = batch['nextPdfCursor'] as String;
    }
    expect(hit?['pageNumber'], 257);
    expect(hit?['snippet'], contains('正文😀 needle'));
    expect(loaded, List.generate(257, (i) => i));
  });

  test('cursor cannot cross queries, windows or same-size same-mtime replacements', () async {
    final first = (await search('start'))!;
    final cursor = first['nextPdfCursor'] as String;
    expect(await search(cursor, query: 'different'), isNull);
    expect(await search(cursor, window: 'other'), isNull);
    final previous = await file.lastModified();
    await file.writeAsString('pdf fixture B');
    await file.setLastModified(previous);
    expect(await search(cursor), isNull);
    expect(opens, 1, reason: 'stale cursor rejected before decoder open');
    expect(closes, 1);
  });

  test('read exposes bounded prefix and does not retain decoder', () async {
    final page = await inspectUnmountedPdf(workspace: workspace, tab: tab, files: files,
        windowId: 'one', action: 'read_editor_tab', arguments: {'offset': 0, 'maxChars': 1024},
        isCurrent: () => live, openDocument: open);
    expect(page?['text'], contains('128 of 300 pages'));
    expect(page?['dirty'], false);
    expect(loaded.length, 128);
    expect(opens, 1);
    expect(closes, 1);
  });

  test('failed extraction, invalidated owner and file mutation dispose document', () async {
    load = (_) async => null;
    expect(await search('start'), isNull);
    expect(closes, 1);
    load = (_) async { live = false; return 'needle'; };
    expect(await search('start'), isNull);
    expect(closes, 2);
    live = true;
    load = (_) async { await file.writeAsString('changed file content'); return 'needle'; };
    expect(await search('start'), isNull);
    expect(closes, 3);
  });

  test('oversized and missing files are not opened by decoder', () async {
    final handle = await file.open(mode: FileMode.write);
    await handle.truncate(64 * 1024 * 1024 + 1);
    await handle.close();
    expect(await search('start'), isNull);
    await file.delete();
    expect(await search('start'), isNull);
    expect(opens, 0);
  });
}
