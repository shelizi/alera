import 'dart:io';

import 'package:alera/src/features/workbench/application/mcp_unmounted_editor.dart';
import 'package:alera/src/features/workbench/application/untitled_draft_store.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/rust/frb_generated.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final dll = Platform.environment['ALERA_NATIVE_GIT_TEST_DLL'];
  test(
    'real native editor decoding preserves UTF16, display tabs and source bytes',
    () async {
      final dllPath = dll!;
      expect(File(dllPath).existsSync(), true);
      await RustLib.init(externalLibrary: ExternalLibrary.open(dllPath));
      final root = await Directory.systemTemp.createTemp(
        'alera-mcp-editor-native-',
      );
      final editors = EditorSessionRegistry();
      final files = WorkspaceFileService();
      try {
        final file = File(p.join(root.path, 'utf16.txt'));
        final raw = '\t正文😀\r\nsecond line\r\n';
        final bytes = [
          0xff,
          0xfe,
          for (final unit in raw.codeUnits) ...[unit & 255, unit >> 8],
        ];
        await file.writeAsBytes(bytes);
        final now = DateTime(2026);
        final workspace = Workspace(
          id: 'w',
          projectId: 'p',
          name: 'fixture',
          path: root.path,
          createdAt: now,
          updatedAt: now,
          kind: .main,
          status: .active,
        );
        final tab = WorkspaceTabRecord(
          id: 'tab',
          workspaceId: 'w',
          kind: .editor,
          title: 'utf16.txt',
          createdAt: now,
          updatedAt: now,
          payload: const {workspaceTabFilePathPayloadKey: 'utf16.txt'},
        );
        final original = await files.readEditorTextFile(
          workspacePath: root.path,
          relativePath: 'utf16.txt',
          tabSize: 3,
        );
        expect(original.displayContent, contains('   正文😀'));
        final doc = editors.documentFor('tab')
          ..attachFile(workspacePath: root.path, relativePath: 'utf16.txt')
          ..acceptNativeLoaded(
            encoding: original.encoding,
            contentToken: original.contentToken,
            documentVersion: 1,
            requestedEncoding: original.encoding,
          );
        final result = await readUnmountedEditorSnapshot(
          workspace: workspace,
          tab: tab,
          files: files,
          editors: editors,
          drafts: UntitledDraftStore(supportDirectory: () async => root),
          tabSize: 3,
          isCurrent: () => true,
        );
        expect(result, (text: original.displayContent, dirty: false));
        expect(doc.currentText, isNull);
        expect(await file.readAsBytes(), bytes);
      } finally {
        editors.dispose();
        await files.dispose();
        await root.delete(recursive: true);
      }
    },
    skip: dll == null || dll.isEmpty
        ? 'Set ALERA_NATIVE_GIT_TEST_DLL to compatible Alera native library.'
        : false,
  );
}
