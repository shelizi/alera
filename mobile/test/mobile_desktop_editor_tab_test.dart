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
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_autosave_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_autosave_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

String _sha(String text) => sha256.convert(utf8.encode(text)).toString();

class _AutosavePreferences implements MobileEditorAutosaveRepository {
  _AutosavePreferences(this.prefs);
  MobileEditorAutosavePrefs prefs;
  @override
  Future<MobileEditorAutosavePrefs> load() async => prefs;
  @override
  Future<void> save(MobileEditorAutosavePrefs prefs) async =>
      this.prefs = prefs;
}

class _Files implements MobileRuntimeClient {
  final files = <String, String>{
    'src/a.dart': 'void main() {}',
    'src/b.dart': 'second file',
  };
  final reads = <String>[];
  final saves = <(String, String, String, String)>[];
  bool writable = true;
  bool languageSupported = false;
  Set<String> enabledLanguages = {'dart'};
  final languageRequests = <MobileLanguageNavigationQuery>[];
  final languageCancels = <String>[];
  Future<MobileLanguageNavigationResult> Function(
    MobileLanguageNavigationQuery,
  )?
  languageResponse;
  bool wrongReceipt = false;
  Completer<void>? saveGate;

  @override
  bool get supportsLanguageNavigation => languageSupported;
  @override
  Future<Set<String>> loadLanguageNavigationStatus(String workspaceId) async {
    expect(workspaceId, 'workspace-1');
    return enabledLanguages;
  }

  @override
  Future<MobileLanguageNavigationResult> navigateWorkspaceLanguage(
    MobileLanguageNavigationQuery query,
  ) {
    languageRequests.add(query);
    return languageResponse!(query);
  }

  @override
  Future<bool> cancelWorkspaceLanguage(String requestToken) async {
    languageCancels.add(requestToken);
    return true;
  }

  @override
  bool get supportsCodexWorkspaceFiles => true;
  @override
  bool get supportsWorkspaceTextEdit => writable;
  @override
  bool get supportsWorkspaceTextCreate => false;
  @override
  bool get supportsWorkspaceRegularCopy => false;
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
  MobileEditorAutosavePrefs autosave = MobileEditorAutosavePrefs.defaults,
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
        mobileEditorAutosaveRepositoryProvider.overrideWithValue(
          _AutosavePreferences(autosave),
        ),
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

Map<String, Object?> _languageLocation(
  String path,
  String text,
  int line,
  int character,
) => {
  'relativePath': path,
  'line': line,
  'character': character,
  'sha256': _sha(text),
};

MobileLanguageNavigationResult _languageResult(
  MobileLanguageNavigationQuery query,
  List<Map<String, Object?>> locations, {
  int rejected = 0,
  bool truncated = false,
}) => MobileLanguageNavigationResult.parse({
  'workspaceId': query.workspaceId,
  'requestToken': query.requestToken,
  'sourceSha256': query.sourceSha256,
  'locations': locations,
  'rejected': rejected,
  'truncated': truncated,
}, query);

Future<void> _language(
  WidgetTester tester,
  MobileLanguageNavigationKind kind, {
  bool settle = true,
}) async {
  await tester.tap(find.byTooltip('Language navigation'));
  await tester.pumpAndSettle();
  await tester.tap(find.text(kind.label));
  if (settle) {
    await tester.pumpAndSettle();
  } else {
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
  }
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets(
    'LSP definition uses the exact unsaved draft and moves UTF-16 caret',
    (tester) async {
      final files = _Files()..languageSupported = true;
      files.languageResponse = (query) async => _languageResult(query, [
        _languageLocation(query.relativePath, query.text, 1, 2),
      ]);
      await _mount(tester, files);
      await tester.enterText(_field, 'call\r\n🦀definition');
      _draft(tester).selection = const TextSelection.collapsed(offset: 1);
      await tester.pump();
      await _language(tester, MobileLanguageNavigationKind.definition);
      final sent = files.languageRequests.single;
      expect(sent.text, 'call\r\n🦀definition');
      expect(sent.caretUtf16, 1);
      expect(sent.expectedSha256, _sha('void main() {}'));
      expect(_draft(tester).selection.extentOffset, 8);
      expect(files.saves, isEmpty);
    },
  );

  testWidgets(
    'references list opens a verified second file and Back preserves source draft',
    (tester) async {
      final files = _Files()..languageSupported = true;
      files.files['src/b.dart'] = 'header\r\n🦀target';
      files.languageResponse = (query) async => _languageResult(
        query,
        [
          _languageLocation(query.relativePath, query.text, 0, 0),
          _languageLocation('src/b.dart', files.files['src/b.dart']!, 1, 2),
        ],
        rejected: 1,
        truncated: true,
      );
      await _mount(tester, files);
      await tester.enterText(_field, 'unsaved source');
      await tester.pump();
      await _language(tester, MobileLanguageNavigationKind.references);
      expect(find.textContaining('Partial results'), findsOneWidget);
      await tester.tap(find.text('src/b.dart'));
      await tester.pumpAndSettle();
      expect(find.text('Edit src/b.dart'), findsOneWidget);
      expect(_draft(tester).selection.extentOffset, 10);
      expect(_draft(tester).text, 'header\r\n🦀target');
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(_draft(tester).text, 'unsaved source');
      expect(files.saves, isEmpty);
    },
  );

  testWidgets('implementation refuses a target with a changed disk digest', (
    tester,
  ) async {
    final files = _Files()..languageSupported = true;
    files.languageResponse = (query) async => _languageResult(query, [
      _languageLocation('src/b.dart', 'old target', 0, 0),
    ]);
    await _mount(tester, files);
    await _language(tester, MobileLanguageNavigationKind.implementation);
    expect(find.text('Edit src/a.dart'), findsOneWidget);
    expect(find.textContaining('target file changed'), findsOneWidget);
    expect(files.saves, isEmpty);
  });

  testWidgets(
    'changing the draft cancels the exact query and ignores its late result',
    (tester) async {
      final files = _Files()..languageSupported = true;
      final pending = Completer<MobileLanguageNavigationResult>();
      files.languageResponse = (_) => pending.future;
      await _mount(tester, files);
      await _language(
        tester,
        MobileLanguageNavigationKind.definition,
        settle: false,
      );
      final query = files.languageRequests.single;
      expect(find.byTooltip('Cancel language navigation'), findsOneWidget);
      await tester.enterText(_field, 'new draft');
      await tester.pump();
      expect(files.languageCancels, [query.requestToken]);
      pending.complete(
        _languageResult(query, [
          _languageLocation('src/b.dart', files.files['src/b.dart']!, 0, 0),
        ]),
      );
      await tester.pumpAndSettle();
      expect(_draft(tester).text, 'new draft');
      expect(find.text('Edit src/b.dart'), findsNothing);
      expect(files.reads, ['src/a.dart']);
    },
  );

  testWidgets('old or unapproved Host never receives a navigation query', (
    tester,
  ) async {
    final files = _Files();
    await _mount(tester, files);
    await _language(tester, MobileLanguageNavigationKind.definition);
    expect(find.textContaining('Update the paired Host'), findsOneWidget);
    files.languageSupported = true;
    files.enabledLanguages = {};
    await _language(tester, MobileLanguageNavigationKind.definition);
    expect(files.languageRequests, isEmpty);
  });
  testWidgets(
    'autosave debounces edits and uses acknowledged hash for subsequent saves',
    (tester) async {
      final files = _Files();
      await _mount(
        tester,
        files,
        autosave: const MobileEditorAutosavePrefs(
          enabled: true,
          delaySeconds: 2,
        ),
      );
      await tester.enterText(_field, 'first draft');
      await tester.pump(const Duration(seconds: 1));
      expect(files.saves, isEmpty);
      await tester.enterText(_field, 'second draft');
      await tester.pump(const Duration(milliseconds: 1500));
      expect(files.saves, isEmpty);
      await tester.pump(const Duration(milliseconds: 500));
      await tester.pumpAndSettle();
      expect(files.saves.single, (
        'workspace-1',
        'src/a.dart',
        _sha('void main() {}'),
        'second draft',
      ));
      expect(find.byType(WorkspaceTextEditorScreen), findsOneWidget);
      expect(find.byTooltip('Unsaved file edits'), findsNothing);
      await tester.enterText(_field, 'third draft');
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(files.saves.last.$3, _sha('second draft'));
      expect(files.files['src/a.dart'], 'third draft');
      expect(files.saves, hasLength(2));
    },
  );

  testWidgets(
    'autosave keeps a late draft received while a Host write is pending',
    (tester) async {
      final files = _Files()..saveGate = Completer<void>();
      await _mount(
        tester,
        files,
        autosave: const MobileEditorAutosavePrefs(enabled: true),
      );
      await tester.enterText(_field, 'first edit');
      await tester.pump(const Duration(seconds: 1));
      await tester.pump();
      expect(files.saves, hasLength(1));
      _draft(tester).value = const TextEditingValue(
        text: 'late IME commit',
        selection: TextSelection.collapsed(offset: 15),
      );
      await tester.pump(const Duration(seconds: 3));
      expect(files.saves, hasLength(1));
      files.saveGate!.complete();
      files.saveGate = null;
      await tester.pumpAndSettle();
      expect(files.files['src/a.dart'], 'first edit');
      expect(_draft(tester).text, 'late IME commit');
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(files.saves.last.$3, _sha('first edit'));
      expect(files.files['src/a.dart'], 'late IME commit');
      expect(files.saves, hasLength(2));
    },
  );

  testWidgets(
    'standalone editor autosaves without closing and reloads preview on Back',
    (tester) async {
      final files = _Files();
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            hostConnectionControllerProvider.overrideWith2(
              (_) => _Connection(files),
            ),
            mobileEditorAutosaveRepositoryProvider.overrideWithValue(
              _AutosavePreferences(
                const MobileEditorAutosavePrefs(enabled: true),
              ),
            ),
          ],
          child: const MaterialApp(
            home: WorkspaceFileViewerScreen(
              hostId: 'host-1',
              workspaceId: 'workspace-1',
              relativePath: 'src/a.dart',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Edit text'));
      await tester.pumpAndSettle();
      await tester.enterText(_field, 'saved from standalone');
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(files.saves, hasLength(1));
      expect(find.byType(WorkspaceTextEditorScreen), findsOneWidget);
      expect(files.files['src/a.dart'], 'saved from standalone');
      final before = files.reads.length;
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.byType(WorkspaceTextEditorScreen), findsNothing);
      expect(files.reads.length, greaterThan(before));
      await tester.tap(find.byTooltip('Edit text'));
      await tester.pumpAndSettle();
      expect(_draft(tester).text, 'saved from standalone');
    },
  );

  testWidgets(
    'autosave skips IME composition and pauses while in background or another tab',
    (tester) async {
      final files = _Files();
      await _mount(
        tester,
        files,
        autosave: const MobileEditorAutosavePrefs(enabled: true),
      );
      await tester.showKeyboard(_field);
      _draft(tester).value = const TextEditingValue(
        text: '注音',
        selection: TextSelection.collapsed(offset: 2),
        composing: TextRange(start: 0, end: 2),
      );
      await tester.pump(const Duration(seconds: 3));
      expect(files.saves, isEmpty);
      _draft(tester).value = _draft(tester).value
          .copyWith(composing: TextRange.empty);
      await tester.pump();
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      await tester.pump(const Duration(seconds: 3));
      expect(files.saves, isEmpty);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pump();
      await _select(tester, 'Terminal');
      await tester.pump(const Duration(seconds: 3));
      expect(files.saves, isEmpty);
      await _select(tester, 'a.dart •');
      expect(_draft(tester).text, '注音');
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(files.saves.single.$4, '注音');
    },
  );

  testWidgets(
    'conflict blocks autosave across edits and tab remount until explicit manual action',
    (tester) async {
      final files = _Files();
      await _mount(
        tester,
        files,
        autosave: const MobileEditorAutosavePrefs(enabled: true),
      );
      await tester.enterText(_field, 'my changes');
      files.files['src/a.dart'] = 'desktop edit';
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(files.saves, hasLength(1));
      expect(
        find.textContaining('This file changed on the host'),
        findsOneWidget,
      );
      expect(_draft(tester).text, 'my changes');
      await tester.enterText(_field, 'keep my changes');
      await tester.pump(const Duration(seconds: 3));
      await _select(tester, 'Terminal');
      await _select(tester, 'a.dart •');
      await tester.pump(const Duration(seconds: 3));
      expect(files.saves, hasLength(1));
      expect(_draft(tester).text, 'keep my changes');
      expect(files.files['src/a.dart'], 'desktop edit');
      expect(find.textContaining('Autosave paused'), findsOneWidget);
      await _save(tester);
      expect(files.saves, hasLength(2));
      expect(files.files['src/a.dart'], 'desktop edit');
    },
  );

  testWidgets(
    'autosave pauses on a wrong receipt and protects manual confirmation',
    (tester) async {
      final files = _Files()..wrongReceipt = true;
      await _mount(
        tester,
        files,
        autosave: const MobileEditorAutosavePrefs(enabled: true),
      );
      await tester.enterText(_field, 'unconfirmed');
      await tester.pump();
      await tester.tap(find.byTooltip('Save file'));
      await tester.pumpAndSettle();
      expect(find.text('Save changes to host?'), findsOneWidget);
      await tester.pump(const Duration(seconds: 3));
      expect(files.saves, isEmpty);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(files.saves, hasLength(1));
      expect(
        find.text(
          'Could not save text changes. Autosave is paused. Use Save to retry.',
        ),
        findsOneWidget,
      );
      await tester.pump(const Duration(seconds: 3));
      expect(files.saves, hasLength(1));
      expect(_draft(tester).text, 'unconfirmed');
      expect(find.byTooltip('Unsaved file edits'), findsOneWidget);
    },
  );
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
        find.text(
          'Could not save text changes. Autosave is paused. Use Save to retry.',
        ),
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

  testWidgets(
    'selected file tab shows close button and closes without terminating a PTY',
    (tester) async {
      final files = _Files();
      final terminal = await _mount(tester, files);
      final editorChip = tester.widget<InputChip>(
        find.byKey(const ValueKey('workspace-tab-chip-editor')),
      );
      final termChip = tester.widget<InputChip>(
        find.byKey(const ValueKey('workspace-tab-chip-term')),
      );
      expect(editorChip.onDeleted, isNotNull);
      expect(termChip.onDeleted, isNull);

      await tester.tap(find.byTooltip('Close Tab'));
      await tester.pumpAndSettle();
      expect(find.text('Close Tab'), findsOneWidget);
      expect(find.text('Unsaved changes will be lost.'), findsNothing);
      await tester.tap(find.widgetWithText(FilledButton, 'Close'));
      await tester.pumpAndSettle();

      expect(terminal.calls, contains('removeTab editor'));
      expect(
        terminal.calls.where((call) => call.startsWith('terminate ')),
        isEmpty,
      );
      expect(
        find.byKey(const ValueKey('workspace-tab-chip-editor')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'long-press and secondary tap on file tab offer Close Tab and clear local draft',
    (tester) async {
      final files = _Files();
      final terminal = await _mount(tester, files);
      await tester.enterText(_field, 'unsaved edit');
      await tester.pumpAndSettle();
      expect(find.byTooltip('Unsaved file edits'), findsOneWidget);

      await _select(tester, 'Terminal');
      final editorChip = tester.widget<InputChip>(
        find.byKey(const ValueKey('workspace-tab-chip-editor')),
      );
      expect(editorChip.onDeleted, isNull);

      await tester.tap(
        find.byKey(const ValueKey('workspace-tab-chip-editor')),
        buttons: kSecondaryMouseButton,
      );
      await tester.pumpAndSettle();
      expect(find.text('Close Tab'), findsOneWidget);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();

      await tester.longPress(
        find.byKey(const ValueKey('workspace-tab-chip-editor')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Close Tab'));
      await tester.pumpAndSettle();
      expect(find.text('Unsaved changes will be lost.'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('workspace-tab-chip-editor')),
        findsOneWidget,
      );
      expect(find.byTooltip('Unsaved file edits'), findsOneWidget);

      await tester.longPress(
        find.byKey(const ValueKey('workspace-tab-chip-editor')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Close Tab'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Close'));
      await tester.pumpAndSettle();

      expect(terminal.calls, contains('removeTab editor'));
      expect(
        terminal.calls.where((call) => call.startsWith('terminate ')),
        isEmpty,
      );
      expect(
        find.byKey(const ValueKey('workspace-tab-chip-editor')),
        findsNothing,
      );
      expect(find.byTooltip('Unsaved file edits'), findsNothing);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.text('Leave with unsaved files?'), findsNothing);
      expect(find.text('Open workspace'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
}
