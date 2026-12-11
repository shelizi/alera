import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:pdfrx/pdfrx.dart';

import '../domain/workspace.dart';
import '../domain/workspace_tab_record.dart';
import 'mcp_editor_snapshot.dart';
import 'mcp_pdf_text_cache.dart';
import 'workspace_file_service.dart';

typedef McpHeadlessPdfDocument = ({
  int pageCount,
  Future<String?> Function(int index) loadPage,
  Future<void> Function() dispose,
});
typedef McpHeadlessPdfOpen = Future<McpHeadlessPdfDocument> Function(Uint8List bytes);

Future<McpHeadlessPdfDocument> _openPdf(Uint8List bytes) async {
  await pdfrxFlutterInitialize();
  final document = await PdfDocument.openData(bytes);
  return (
    pageCount: document.pages.length,
    loadPage: (index) async => (await document.pages[index].loadText())?.fullText,
    dispose: document.dispose,
  );
}

/// Headless inspection of an exact unmounted PDF Tab. Only a bounded immutable
/// byte snapshot of its canonical workspace file can reach the PDF engine.
/// No mounted UI state, native handles, or full text survive a request.
Future<Map<String, Object?>?> inspectUnmountedPdf({
  required Workspace workspace,
  required WorkspaceTabRecord tab,
  required WorkspaceFileService files,
  required String windowId,
  required String action,
  required Map arguments,
  required bool Function() isCurrent,
  McpHeadlessPdfOpen openDocument = _openPdf,
}) async {
  const maxFileBytes = 64 * 1024 * 1024;
  final path = tab.filePath;
  if (tab.kind != WorkspaceTabKind.pdf || path == null ||
      tab.workspaceId != workspace.id || !workspace.isActive ||
      workspace.isArchived || !isCurrent()) return null;
  final searching = action == 'search_editor_tab';
  final query = arguments['query'];
  final cursor = arguments['pdfCursor'];
  if (searching) {
    if (query is! String || query.trim().isEmpty || query.length > 512 ||
        cursor is! String || (cursor != 'start' &&
            !RegExp(r'^[0-9a-f]{32}:[1-9][0-9]{0,7}$').hasMatch(cursor))) return null;
  } else if (action != 'read_editor_tab' || arguments.containsKey('pdfCursor')) {
    return null;
  }
  try {
    Future<ResolvedWorkspaceFile> resolve() => files.resolveWorkspaceFilePath(
        workspacePath: workspace.path, relativePath: path);
    final initial = await resolve();
    if (!isCurrent() || initial.length < 1 || initial.length > maxFileBytes) return null;
    Future<bool> unchanged() async {
      if (!isCurrent()) return false;
      final fresh = await resolve();
      return isCurrent() && fresh.path == initial.path &&
          fresh.length == initial.length && fresh.modifiedMicros == initial.modifiedMicros;
    }
    final file = await File(initial.path).open();
    late final Uint8List bytes;
    try {
      if (!isCurrent() || await file.length() != initial.length) return null;
      bytes = await file.read(initial.length + 1);
      if (bytes.length != initial.length) return null;
    } finally {
      await file.close();
    }
    if (!await unchanged()) return null;
    // Include content, file identity, view lifetime and query in the revision.
    // A replacement with the same size and timestamp cannot reuse a cursor.
    final revision = sha256.convert(utf8.encode(jsonEncode([
      windowId, workspace.projectId, workspace.id, workspace.path,
      tab.id, tab.createdAt.microsecondsSinceEpoch, path, initial.path,
      initial.modifiedMicros, initial.length, sha256.convert(bytes).toString(),
      if (searching) query,
    ]))).toString().substring(0, 32);
    if (searching && cursor != 'start' && !(cursor as String).startsWith('$revision:')) return null;
    if (!isCurrent()) return null;
    final document = await openDocument(bytes);
    Map<String, Object?>? result;
    try {
      if (!isCurrent() || document.pageCount < 1) return null;
      final cache = McpPdfTextCache();
      if (searching) {
        result = await cache.searchBatch(document: document, pageCount: document.pageCount,
            loadPage: document.loadPage, isCurrent: isCurrent,
            query: query as String, cursor: cursor as String, verifiedRevision: revision);
      } else {
        final snapshot = await cache.prepare(document: document, pageCount: document.pageCount,
            loadPage: document.loadPage, isCurrent: isCurrent);
        if (snapshot != null) {
          result = inspectMcpEditorText(text: snapshot, dirty: false,
              action: action, arguments: arguments);
        }
      }
    } finally {
      await document.dispose();
    }
    if (result == null || !await unchanged()) return null;
    return result;
  } catch (_) {
    return null;
  }
}
