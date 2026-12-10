import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

String _sha(String text) => sha256.convert(utf8.encode(text)).toString();

class _Files implements MobileRuntimeClient {
  final files = <String, String>{
    'src/a.dart': 'void main() {}',
    'src/b.dart': 'second file',
  };
  final reads = <String>[];
  final saves = <(String, String, String, String)>[];
  bool writable = true;
  bool wrongReceipt = false;
  Completer<void>? saveGate;

  @override
  bool get supportsCodexWorkspaceFiles => true;
  @override
  bool get supportsWorkspaceTextEdit => writable;
  @override
  bool get supportsWorkspaceFileDiff => false;
  @override
  bool get supportsWorkspaceGitFileHistory => false;
  @override
  bool get supportsWorkspaceGitFileCompare => false;
  @override
  bool get supportsWorkspaceGitFileLatest => false;
  @override
  bool get supportsWorkspaceGitBlame => false;
  @override
  bool get supportsWorkspaceTextRename => false;
  @override
  bool get supportsWorkspaceTextMove => false;
  @override
  bool get supportsWorkspaceTextTrash => false;
  @override
  bool get supportsWorkspaceNativeTrash => false;
  @override
  bool get supportsWorkspaceCrossVolumeTrash => false;

  @override
  Future<MobileWorkspaceFileRange> readWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    String? cwd,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  }) async {
    expect(workspaceId, 'workspace-1');
    reads.add(relativePath);
    final bytes = utf8.encode(files[relativePath]!);
    final next = (offset + length).clamp(offset, bytes.length);
    return MobileWorkspaceFileRange(
      relativePath: relativePath,
      offset: offset,
      nextOffset: next,
      totalBytes: bytes.length,
      mimeType: 'text/plain',
      isText: true,
      bytes: bytes.sublist(offset, next),
    );
  }

  @override
  Future<MobileWorkspaceTextSaveResult> saveWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String expectedSha256,
    required String text,
  }) async {
    saves.add((workspaceId, relativePath, expectedSha256, text));
    if (saveGate != null) await saveGate!.future;
    if (expectedSha256 != _sha(files[relativePath]!)) {
      throw const MobileRuntimeConflictException(
        code: 'mobile_workspace_file_changed',
        message: 'changed',
      );
    }
    if (wrongReceipt) {
      return MobileWorkspaceTextSaveResult(
        relativePath: 'src/b.dart',
        sha256: _sha(text),
        sizeBytes: utf8.encode(text).length,
      );
    }
    files[relativePath] = text;
    return MobileWorkspaceTextSaveResult(
      relativePath: relativePath,
      sha256: _sha(text),
      sizeBytes: utf8.encode(text).length,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

WorkspaceTabSummary _fileTab(String id, String title, String path) =>
    WorkspaceTabSummary(
      id: id,
      workspaceId: 'workspace-1',
      kind: 'editor',
      title: title,
      payload: {'filePath': path},
    );

Future<FakeTerminalClient> _mount(
  WidgetTester tester,
  _Files files, {
  Size size = const Size(390, 844),
  double textScale = 1,
}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  final terminal = FakeTerminalClient()
    ..workspaceFiles = ['src/a.dart', 'src/b.dart']
    ..tabs = [
      fakeTab(id: 'term', title: 'Terminal'),
      _fileTab('editor', 'a.dart', 'src/a.dart'),
      const WorkspaceTabSummary(
        id: 'external',
        workspaceId: 'workspace-1',
        kind: 'editor',
        title: 'External',
        payload: {
          'externalFilePath': 'C:/private.txt',
          'filePath': 'src/a.dart',
        },
      ),
    ];
  addTearDown(terminal.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => terminal),
        workspaceClientProvider('host-1').overrideWith((ref) async => terminal),
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(files),
        ),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: child!,
        ),
        home: Builder(
          builder: (context) => Scaffold(
            body: FilledButton(
              onPressed: () => Navigator.of(context).push(
                MaterialPageRoute<void>(
                  builder: (_) => const WorkspaceTabsScreen(
                    hostId: 'host-1',
                    initialTabId: 'editor',
                    selectFallbackTab: false,
                    workspace: WorkspaceSummary(
                      id: 'workspace-1',
                      projectId: 'project-1',
                      name: 'Workspace',
                      path: '/repo',
                    ),
                  ),
                ),
              ),
              child: const Text('Open workspace'),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('Open workspace'));
  await tester.pumpAndSettle();
  return terminal;
}

final _field = find.byKey(const ValueKey('workspace-text-editor'));
TextEditingController _draft(WidgetTester tester) =>
    tester.widget<TextField>(_field).controller!;

Future<void> _select(WidgetTester tester, String label) async {
  final chip = find.text(label).hitTestable();
  if (chip.evaluate().isEmpty) {
    await tester.ensureVisible(find.text(label));
    await tester.pumpAndSettle();
  }
  await tester.tap(find.text(label).hitTestable());
  await tester.pumpAndSettle();
}

Future<void> _save(WidgetTester tester, {bool settle = true}) async {
  await tester.tap(find.byTooltip('Save file'));
  await tester.pumpAndSettle();
  await tester.tap(find.widgetWithText(FilledButton, 'Save'));
  if (settle) {
    await tester.pumpAndSettle();
  } else {
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
  }
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets(
    'narrow embedded editor keeps text and save accessible above keyboard',
    (tester) async {
      final files = _Files();
      final terminal = await _mount(
        tester,
        files,
        size: const Size(320, 640),
        textScale: 1.25,
      );
      addTearDown(tester.view.resetViewInsets);
      await tester.enterText(_field, 'void main() { print("mobile"); }');
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();
      expect(_field.hitTestable(), findsOneWidget);
      expect(find.byTooltip('Save file').hitTestable(), findsOneWidget);
      expect(
        find.byTooltip('Unsaved file edits').hitTestable(),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      await _save(tester);
      expect(files.saves, hasLength(1));
      expect(terminal.attachments, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'desktop editor opens directly, preserves drafts and saves repeatedly without leaving the workspace',
    (tester) async {
      final files = _Files();
      final terminal = await _mount(tester, files);
      expect(find.byType(WorkspaceTextEditorScreen), findsOneWidget);
      expect(_draft(tester).text, 'void main() {}');
      expect(terminal.attachments, isEmpty);
      await tester.enterText(_field, 'void main() { print("one"); }');
      await tester.pumpAndSettle();
      expect(find.text('a.dart •'), findsOneWidget);
      expect(find.byTooltip('Unsaved file edits'), findsOneWidget);
      await _select(tester, 'Terminal');
      expect(find.byType(TerminalTabView), findsOneWidget);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.text('Leave with unsaved files?'), findsOneWidget);
      await tester.tap(find.text('Keep editing'));
      await tester.pumpAndSettle();
      await _select(tester, 'a.dart •');
      expect(_draft(tester).text, 'void main() { print("one"); }');
      expect(files.reads, ['src/a.dart']);

      files.saveGate = Completer<void>();
      await _save(tester, settle: false);
      await tester.tap(find.text('Terminal').hitTestable());
      await tester.pump(const Duration(milliseconds: 100));
      expect(find.byType(WorkspaceTextEditorScreen), findsOneWidget);
      expect(find.byType(TerminalTabView), findsNothing);
      files.saveGate!.complete();
      files.saveGate = null;
      await tester.pumpAndSettle();
      expect(files.saves.single, (
        'workspace-1',
        'src/a.dart',
        _sha('void main() {}'),
        'void main() { print("one"); }',
      ));
      expect(find.text('a.dart •'), findsNothing);
      expect(find.byType(WorkspaceTextEditorScreen), findsOneWidget);
      await tester.enterText(_field, 'void main() { print("two"); }');
      await tester.pumpAndSettle();
      await _save(tester);
      expect(files.saves.last.$3, _sha('void main() { print("one"); }'));
      expect(files.files['src/a.dart'], 'void main() { print("two"); }');
      expect(find.byType(WorkspaceTextEditorScreen), findsOneWidget);
      expect(find.byTooltip('Unsaved file edits'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'retargeted desktop preview cannot reuse another file draft and conflicts preserve the original draft',
    (tester) async {
      final files = _Files();
      final terminal = await _mount(tester, files);
      await tester.enterText(_field, 'unsaved old path');
      await tester.pumpAndSettle();
      files.files['src/a.dart'] = 'desktop changed';
      await _save(tester);
      expect(
        find.textContaining('This file changed on the host'),
        findsOneWidget,
      );
      expect(_draft(tester).text, 'unsaved old path');
      expect(files.files['src/a.dart'], 'desktop changed');
      expect(find.byTooltip('Unsaved file edits'), findsOneWidget);
      final container = ProviderScope.containerOf(
        tester.element(find.byType(WorkspaceTabsScreen)),
      );
      terminal.tabs = [
        fakeTab(id: 'term', title: 'Terminal'),
        _fileTab('editor', 'b.dart', 'src/b.dart'),
      ];
      container.invalidate(tabsControllerProvider('host-1', 'workspace-1'));
      await tester.pumpAndSettle();
      expect(_draft(tester).text, 'second file');
      expect(find.text('b.dart •'), findsNothing);
      await tester.tap(find.byTooltip('Unsaved file edits'));
      await tester.pumpAndSettle();
      expect(find.text('src/a.dart'), findsOneWidget);
      expect(find.byTooltip('Copy draft'), findsOneWidget);
      await tester.tap(find.text('Close'));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'an incorrect save receipt retains the draft until explicit discard',
    (tester) async {
      final files = _Files()..wrongReceipt = true;
      await _mount(tester, files);
      await tester.enterText(_field, 'not confirmed');
      await tester.pumpAndSettle();
      await _save(tester);
      expect(
        find.textContaining('Host did not confirm the exact saved file'),
        findsOneWidget,
      );
      expect(_draft(tester).text, 'not confirmed');
      expect(find.text('a.dart •'), findsOneWidget);
      expect(files.files['src/a.dart'], 'void main() {}');
      await _select(tester, 'Terminal');
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.text('Leave with unsaved files?'), findsOneWidget);
      await tester.tap(find.text('Discard & leave'));
      await tester.pumpAndSettle();
      expect(find.text('Open workspace'), findsOneWidget);
      expect(find.byType(WorkspaceTabsScreen), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'old Host opens read-only file and external tabs never issue a file read',
    (tester) async {
      final files = _Files()..writable = false;
      final terminal = await _mount(tester, files);
      expect(find.byType(WorkspaceFileViewerScreen), findsOneWidget);
      expect(find.byType(WorkspaceTextEditorScreen), findsNothing);
      expect(find.byTooltip('Edit text'), findsNothing);
      expect(files.reads, ['src/a.dart']);
      await _select(tester, 'External');
      expect(
        find.textContaining('External, untitled and special editor tabs'),
        findsOneWidget,
      );
      expect(files.reads, ['src/a.dart']);
      expect(terminal.attachments, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );
}
