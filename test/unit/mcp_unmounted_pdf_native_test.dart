import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera/src/features/workbench/application/mcp_unmounted_pdf.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:pdfrx/pdfrx.dart';
import 'package:path_provider_platform_interface/path_provider_platform_interface.dart';

/// Actual PDFium fixture; opt in on a host with pdfrx native assets installed.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test('native headless PDF engine finds text on a late page', () async {
    final root = await Directory.systemTemp.createTemp('alera-native-pdf-');
    final files = WorkspaceFileService();
    final previousPaths = PathProviderPlatform.instance;
    PathProviderPlatform.instance = _FixturePaths(root.path);
    try {
      // Expose native loader errors directly; the production MCP API
      // intentionally maps native failures to an unavailable snapshot.
      await pdfrxFlutterInitialize();
      final probe = await PdfDocument.openData(Uint8List.fromList(_fixture(145)));
      try {
        expect(probe.pages.length, 145);
        expect((await probe.pages.last.loadText())?.fullText, contains('late native PDF needle'));
      } finally {
        await probe.dispose();
      }
      await File(p.join(root.path, 'native.pdf')).writeAsBytes(_fixture(145));
      final now = DateTime(2026);
      final workspace = Workspace(id: 'w', projectId: 'p', name: 'fixture',
          path: root.path, createdAt: now, updatedAt: now, kind: .main, status: .active);
      final tab = WorkspaceTabRecord(id: 'pdf', workspaceId: 'w', kind: .pdf,
          title: 'native.pdf', createdAt: now, updatedAt: now,
          payload: const {workspaceTabFilePathPayloadKey: 'native.pdf'});
      var cursor = 'start';
      var scanned = 0;
      Map<String, Object?>? hit;
      for (var batch = 0; batch < 145; batch++) {
        final result = await inspectUnmountedPdf(workspace: workspace, tab: tab,
            files: files, windowId: 'native-smoke', action: 'search_editor_tab',
            arguments: {'query': 'late native PDF needle', 'pdfCursor': cursor},
            isCurrent: () => true);
        expect(result, isNotNull, reason: 'PDFium must decode the real PDF fixture');
        scanned += result!['scannedPages'] as int;
        if (result['found'] == true) { hit = result; break; }
        cursor = result['nextPdfCursor'] as String;
      }
      expect(hit?['pageNumber'], 145);
      expect(scanned, 145);
    } finally {
      PathProviderPlatform.instance = previousPaths;
      files.dispose();
      await root.delete(recursive: true);
    }
  }, skip: Platform.environment['ALERA_TEST_NATIVE_PDF'] != '1'
      ? 'Set ALERA_TEST_NATIVE_PDF=1 on a host with native PDFium.' : false);
}

class _FixturePaths extends PathProviderPlatform {
  _FixturePaths(this.path);
  final String path;
  @override
  Future<String?> getTemporaryPath() async => path;
  @override
  Future<String?> getApplicationSupportPath() async => path;
  @override
  Future<String?> getApplicationCachePath() async => path;
}

List<int> _fixture(int pages) {
  final objects = <String>[
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Count $pages /Kids [${List.generate(pages, (i) => '${6+i} 0 R').join(' ')}] >>',
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
  ];
  for (final text in ['ordinary page', 'late native PDF needle']) {
    final stream = 'BT /F1 12 Tf 30 140 Td ($text) Tj ET\n';
    objects.add('<< /Length ${stream.length} >>\nstream\n${stream}endstream');
  }
  for (var page = 1; page <= pages; page++) {
    objects.add('<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] '
        '/Resources << /Font << /F1 3 0 R >> >> /Contents ${page == pages ? 5 : 4} 0 R >>');
  }
  final output = StringBuffer('%PDF-1.4\n');
  final offsets = <int>[];
  for (var i = 0; i < objects.length; i++) {
    offsets.add(output.length);
    output.write('${i+1} 0 obj\n${objects[i]}\nendobj\n');
  }
  final xref = output.length;
  output.write('xref\n0 ${objects.length+1}\n0000000000 65535 f \n');
  for (final offset in offsets) {
    output.write('${offset.toString().padLeft(10, '0')} 00000 n \n');
  }
  output.write('trailer\n<< /Size ${objects.length+1} /Root 1 0 R >>\nstartxref\n$xref\n%%EOF\n');
  return ascii.encode(output.toString());
}
