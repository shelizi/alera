import 'dart:async';
import 'dart:io';

import 'package:alera/src/features/workbench/application/mcp_unmounted_editor.dart';
import 'package:alera/src/features/workbench/application/untitled_draft_store.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

class _TextFiles extends WorkspaceFileService {
  int reads = 0;
  int? lastTabSize;
  native.WorkspaceTextEncoding? lastEncoding;
  Future<void> Function()? onRead;

  @override
  Future<native.WorkspaceEditorTextFile> readEditorTextFile({
    required String workspacePath,
    required String relativePath,
    required int tabSize,
    native.WorkspaceTextEncoding? encoding,
  }) async {
    reads++;
    lastTabSize = tabSize;
    lastEncoding = encoding;
    final file = File(p.join(workspacePath, relativePath));
    final raw = await file.readAsString();
    final stat = await file.stat();
    await onRead?.call();
    return native.WorkspaceEditorTextFile(
      rawContent: raw,
      displayContent: raw.replaceAll('\t', ' ' * tabSize),
      contentToken: '${stat.size}:${stat.modified.millisecondsSinceEpoch}',
      modifiedMillis: stat.modified.millisecondsSinceEpoch,
      size: BigInt.from(stat.size),
      encoding: encoding ?? .utf8,
    );
  }
}

void main() {
  late Directory root;
  late Directory project;
  late Workspace workspace;
  late EditorSessionRegistry editors;
  late _TextFiles files;
  late UntitledDraftStore drafts;
  late File file;
  late bool live;
  setUp(() async {
    root = await Directory.systemTemp.createTemp('alera-mcp-editor-');
    project = await Directory(p.join(root.path, 'project')).create();
    file = File(p.join(project.path, 'file.txt'));
    await file.writeAsString('\t保存😀 text');
    final now = DateTime(2026);
    workspace = Workspace(
      id: 'w',
      projectId: 'p',
      name: 'fixture',
      path: project.path,
      createdAt: now,
      updatedAt: now,
      kind: .main,
      status: .active,
    );
    editors = EditorSessionRegistry();
    files = _TextFiles();
    drafts = UntitledDraftStore(supportDirectory: () async => root);
    live = true;
  });
  tearDown(() async {
    editors.dispose();
    await files.dispose();
    await root.delete(recursive: true);
  });

  WorkspaceTabRecord tab([
    Map<String, Object?> payload = const {
      workspaceTabFilePathPayloadKey: 'file.txt',
    },
  ]) => WorkspaceTabRecord(
    id: 'tab',
    workspaceId: 'w',
    kind: .editor,
    title: 'fixture',
    createdAt: DateTime(2026),
    updatedAt: DateTime(2026),
    payload: payload,
  );
  Future<({String text, bool dirty})?> read([WorkspaceTabRecord? record]) =>
      readUnmountedEditorSnapshot(
        workspace: workspace,
        tab: record ?? tab(),
        files: files,
        editors: editors,
        drafts: drafts,
        tabSize: 2,
        isCurrent: () => live,
      );
  probe() => editors.probeMcpEditorTab(
    tabId: 'tab',
    workspacePath: project.path,
    relativePath: 'file.txt',
  );
  EditorDocumentSession document() =>
      editors.documentFor('tab')
        ..attachFile(workspacePath: project.path, relativePath: 'file.txt');
  EditorSessionHandle handle({required bool ready, bool dirty = false}) =>
      EditorSessionHandle(
        isDirty: () => dirty,
        save: () async => fail('must not save'),
        discard: () async => fail('must not discard'),
        isReadyForMcpRead: () => ready,
        snapshotText: () => 'live unsaved',
      );

  test('never loaded and released clean native editor read correct display and encoding', () async {
    expect(probe().mayReadSource, true);
    expect(await read(), (text: '  保存😀 text', dirty: false));
    final doc = document()
      ..acceptNativeLoaded(
        encoding: .utf8,
        contentToken: 'prior',
        documentVersion: 1,
        requestedEncoding: .utf8,
      );
    expect(doc.nativeBacked, true);
    expect(probe().mayReadSource, true);
    expect(await read(), (text: '  保存😀 text', dirty: false));
    expect(files.lastTabSize, 2);
    expect(files.lastEncoding, native.WorkspaceTextEncoding.utf8);
    expect(
      doc.currentText,
      isNull,
      reason: 'fallback never creates or materializes the editor',
    );
  });

  test('retained dirty text and mounted buffers take precedence; unreadable dirty never falls back', () async {
    final doc = document()
      ..acceptNativeLoaded(
        encoding: .utf8,
        contentToken: 'prior',
        documentVersion: 1,
      );
    doc.updateNativeDocumentVersion(2);
    expect(probe().mayReadSource, false);
    expect(await read(), isNull);
    doc.updateCurrentText('retained unsaved');
    expect(probe().text, 'retained unsaved');
    expect(probe().dirty, true);
    expect(await read(), isNull);
    final active = handle(ready: true, dirty: true);
    editors.register('tab', active);
    expect(probe().text, 'live unsaved');
    expect(await read(), isNull);
    editors.unregister('tab', active);
    final loading = handle(ready: false);
    editors.register('tab', loading);
    expect(probe().text, isNull);
    expect(await read(), isNull);
    editors.unregister('tab', loading);
    doc.acceptLoadError(StateError('load failed'));
    expect(await read(), isNull);
    expect(files.reads, 0);
  });

  test(
    'exact path and source type; explicitly registered external editor only',
    () async {
      final outside = File(p.join(root.path, 'external.txt'));
      await outside.writeAsString('external');
      expect(
        await read(tab({workspaceTabFilePathPayloadKey: '../external.txt'})),
        isNull,
      );
      expect(
        await read(tab({workspaceTabFilePathPayloadKey: outside.path})),
        isNull,
      );
      expect(
        await read(tab({workspaceTabExternalFilePathPayloadKey: outside.path})),
        (text: 'external', dirty: false),
      );
      // The user dropped this one into the window. Agents may not read it.
      expect(
        await read(
          tab({
            workspaceTabExternalFilePathPayloadKey: outside.path,
            workspaceTabPrivateFilePayloadKey: true,
          }),
        ),
        isNull,
      );
      document().attachFile(
        workspacePath: project.path,
        relativePath: 'other.txt',
      );
      expect(await read(), isNull);
      expect(files.reads, 1);
    },
  );

  test(
    'durable untitled recovery, missing draft, invalid/oversized/deleted draft',
    () async {
      final record = tab({workspaceTabUntitledPayloadKey: true});
      expect(await read(record), (text: '', dirty: false));
      await drafts.write('tab', 'scratch 😀');
      expect(await read(record), (text: 'scratch 😀', dirty: true));
      final doc = editors.documentFor('tab')..acceptUntitled('memory draft');
      expect(
        editors
            .probeMcpEditorTab(
              tabId: 'tab',
              workspacePath: null,
              relativePath: null,
            )
            .text,
        'memory draft',
      );
      expect(await read(record), isNull);
      expect(doc.isDirty, true);
      editors.forget('tab');
      await drafts.write('tab', 'x' * (4 * 1024 * 1024 + 1));
      expect(await read(record), isNull);
      await drafts.delete('tab');
      expect(await read(record), isNull);
      expect(files.reads, 0);
    },
  );

  test('transient owner, tab closure, and disk modification invalidate async source read', () async {
    files.onRead = () async {
      final mounted = handle(ready: false);
      editors.register('tab', mounted);
      editors.unregister('tab', mounted);
    };
    expect(await read(), isNull);
    files.onRead = () async {
      await file.writeAsString('changed and longer content');
    };
    expect(await read(), isNull);
    files.onRead = () async {
      live = false;
    };
    expect(await read(), isNull);
  });

  test(
    'large source rejected before decoder and closed tab never read',
    () async {
      await file.writeAsString('x' * (4 * 1024 * 1024 + 1));
      expect(await read(), isNull);
      live = false;
      expect(await read(), isNull);
      expect(files.reads, 0);
    },
  );
}
