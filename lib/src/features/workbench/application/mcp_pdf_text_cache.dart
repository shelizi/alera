import 'dart:math';

import 'mcp_editor_snapshot.dart';

/// Bounded lazy text projection of the PDF document already owned by a viewer.
/// Only the caller's open document may supply pages; this never opens a file.
/// Successful snapshots are reused until the viewer retires its generation.
final class McpPdfTextCache {
  static const maxPages = 128;
  static const maxChars = 2 * 1024 * 1024;
  static const maxSearchPages = 16;
  static const _maxDocumentPages = 16777216;
  static const _limit =
      '[PDF text snapshot limited; later pages not included]\n';
  Object? _document;
  String? _text;
  Future<String?>? _pending;
  int _generation = 0;
  String? _searchRevision;

  void reset() {
    _generation++;
    _document = null;
    _text = null;
    _pending = null;
    _searchRevision = null;
  }

  /// Search whole pages of the open document using a forward cursor bound
  /// to this exact document lifetime. Failed pages never count as misses.
  Future<Map<String, Object?>?> searchBatch({
    required Object document,
    required int pageCount,
    required Future<String?> Function(int pageIndex) loadPage,
    required bool Function() isCurrent,
    required String query,
    required String cursor,
    // Only a verified immutable headless file snapshot may supply this.
    String? verifiedRevision,
  }) async {
    if (!isCurrent() || pageCount < 1 || pageCount > _maxDocumentPages ||
        query.trim().isEmpty || query.length > 512) return null;
    if (verifiedRevision != null && !RegExp(r'^[0-9a-f]{32}$').hasMatch(verifiedRevision)) return null;
    if (!identical(document, _document)) {
      if (cursor != 'start' && verifiedRevision == null) return null;
      reset();
      _document = document;
    }
    final generation = _generation;
    bool live() => generation == _generation &&
        identical(document, _document) && isCurrent();
    if (verifiedRevision != null) {
      if (_searchRevision != null && _searchRevision != verifiedRevision) return null;
      _searchRevision = verifiedRevision;
    } else if (cursor == 'start' && _searchRevision == null) {
      final random = Random.secure();
      _searchRevision = List.generate(16, (_) =>
          random.nextInt(256).toRadixString(16).padLeft(2, '0')).join();
    }
    final revision = _searchRevision;
    if (revision == null) return null;
    final start = cursor == 'start' ? 1 : int.tryParse(cursor.split(':').last);
    if (start == null || start < 1 || start > pageCount ||
        (cursor != 'start' && (start < 2 || cursor != '$revision:$start'))) {
      return null;
    }
    final watch = Stopwatch()..start();
    var scanned = 0;
    var chars = 0;
    Map<String, Object?>? hit;
    try {
      while (start + scanned <= pageCount && scanned < maxSearchPages) {
        if (!live()) return null;
        final page = await loadPage(start + scanned - 1);
        if (!live() || page == null) return null;
        final result = inspectMcpEditorText(text: page, dirty: false,
            action: 'search_editor_tab', arguments: {'query': query});
        if (result == null) return null;
        scanned++;
        chars += page.length;
        if (result['found'] == true) {
          hit = result;
          break;
        }
        // Always progress on a large page. Yield and bound typical work.
        if (chars >= maxChars || watch.elapsedMilliseconds >= 750) break;
        await Future<void>.delayed(Duration.zero);
      }
    } catch (_) {
      return null;
    }
    if (!live() || scanned == 0) return null;
    final next = start + scanned;
    return <String, Object?>{
      'found': hit != null,
      'dirty': false,
      'revision': revision,
      'startPage': start,
      'scannedPages': scanned,
      'pageCount': pageCount,
      'nextPdfCursor': hit == null && next <= pageCount ? '$revision:$next' : null,
      if (hit != null) ...{
        'pageNumber': next - 1,
        'snippet': hit['snippet'],
        'line': hit['line'],
        'column': hit['column'],
      },
    };
  }

  String? textFor(Object document) =>
      identical(document, _document) ? _text : null;

  Future<String?> prepare({
    required Object document,
    required int pageCount,
    required Future<String?> Function(int pageIndex) loadPage,
    required bool Function() isCurrent,
  }) {
    if (!isCurrent() || pageCount < 1) return Future.value(null);
    if (!identical(document, _document)) {
      reset();
      _document = document;
    }
    if (_text != null) return Future.value(_text);
    if (_pending != null) return _pending!;
    final generation = _generation;
    bool live() =>
        generation == _generation &&
        identical(document, _document) &&
        isCurrent();
    final job = _project(pageCount, loadPage, live);
    _pending = job
        .then((text) {
          if (!live()) return null;
          _text = text;
          return text;
        })
        .whenComplete(() {
          if (generation == _generation && identical(document, _document)) {
            _pending = null;
          }
        });
    return _pending!;
  }

  Future<String?> _project(
    int pageCount,
    Future<String?> Function(int) loadPage,
    bool Function() live,
  ) async {
    final body = StringBuffer();
    var pages = 0;
    // Reserve header/limit marker space before loading page text.
    final budget = maxChars - 256 - _limit.length;
    try {
      for (var index = 0; index < pageCount && index < maxPages; index++) {
        if (!live()) return null;
        final page = await loadPage(index);
        if (!live() || page == null) return null;
        final label = '\n--- PDF page ${index + 1} ---\n';
        final content = page.isEmpty ? '[No extractable text]\n' : page;
        if (body.length + label.length + content.length + 1 > budget) {
          // Do not present an oversized page as a complete page.
          break;
        }
        body.write(label);
        body.writeln(content);
        pages++;
      }
    } catch (_) {
      return null;
    }
    if (!live()) return null;
    return '[Opened PDF text: $pages of $pageCount pages; no OCR]\n'
        '$body${pages < pageCount ? _limit : ''}';
  }
}
