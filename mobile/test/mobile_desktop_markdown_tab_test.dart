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
import 'package:alera_mobile/src/features/workbench/presentation/mobile_markdown_document.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

final _document =
    '# Intro\n${List.filled(80, 'Introductory paragraph').join('\n')}\n'
    '## 中文 **Setup**\n'
    '${List.filled(80, 'Instructions').join('\n')}\n'
    '![external](https://example.invalid/image.png)\n'
    '<script>not executable</script>\n';

class _Files implements MobileRuntimeClient {
  final reads = <String>[];
  final files = <String, String>{
    'docs/a.md': _document,
    'docs/b.md': '# Different file\nOther body.',
  };
  bool binary = false;
  bool wrongPath = false;

  @override
  bool get supportsCodexWorkspaceFiles => true;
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
  bool get supportsWorkspaceTextEdit => true;
  @override
  bool get supportsWorkspaceTextRename => true;
  @override
  bool get supportsWorkspaceTextMove => true;
  @override
  bool get supportsWorkspaceTextTrash => true;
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
      relativePath: wrongPath ? 'another.md' : relativePath,
      offset: offset,
      nextOffset: next,
      totalBytes: bytes.length,
      mimeType: binary ? 'image/png' : 'text/markdown',
      isText: !binary,
      bytes: bytes.sublist(offset, next),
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

WorkspaceTabSummary _markdown(String path, {String? fragment}) =>
    WorkspaceTabSummary(
      id: 'markdown',
      workspaceId: 'workspace-1',
      kind: 'markdownViewer',
      title: 'Document',
      payload: {'filePath': path, 'markdownFragment': ?fragment},
    );

Future<FakeTerminalClient> _mount(
  WidgetTester tester,
  _Files runtime,
  WorkspaceTabSummary tab, {
  Size size = const Size(390, 844),
  double textScale = 1,
}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  final terminal = FakeTerminalClient()
    ..workspaceFiles = ['docs/a.md', 'docs/b.md']
    ..tabs = [tab, fakeTab(id: 'term', title: 'Terminal')];
  addTearDown(terminal.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => terminal),
        workspaceClientProvider('host-1').overrideWith((ref) async => terminal),
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(runtime),
        ),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: child!,
        ),
        home: const WorkspaceTabsScreen(
          hostId: 'host-1',
          initialTabId: 'markdown',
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
  );
  await tester.pumpAndSettle();
  return terminal;
}

Future<void> _tap(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.tap(target);
  await tester.pumpAndSettle();
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets('narrow Markdown preview keeps Source and Preview accessible', (
    tester,
  ) async {
    final runtime = _Files();
    final terminal = await _mount(
      tester,
      runtime,
      _markdown('docs/a.md', fragment: '中文-setup'),
      size: const Size(320, 640),
      textScale: 1.25,
    );
    expect(
      find.byKey(const ValueKey('markdown-saved-heading')).hitTestable(),
      findsOneWidget,
    );
    await _tap(tester, find.text('Source'));
    expect(find.byType(SelectableText), findsOneWidget);
    await _tap(tester, find.text('Preview'));
    expect(
      find.byKey(const ValueKey('markdown-saved-heading')).hitTestable(),
      findsOneWidget,
    );
    expect(terminal.attachments, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'saved Markdown tab reveals the exact native heading, toggles source, and switches to terminal',
    (tester) async {
      final runtime = _Files();
      final terminal = await _mount(
        tester,
        runtime,
        _markdown('docs/a.md', fragment: '中文-setup'),
      );
      expect(find.byType(WorkspaceFileViewerScreen), findsOneWidget);
      expect(find.byType(MobileMarkdownDocument), findsOneWidget);
      final heading = find.byKey(const ValueKey('markdown-saved-heading'));
      expect(heading, findsOneWidget);
      expect(heading.hitTestable(), findsOneWidget);
      expect(
        tester.widget<Text>(heading).textSpan!.toPlainText(),
        contains('中文 **Setup**'),
      );
      expect(tester.getTopLeft(heading).dy, inInclusiveRange(100, 350));
      expect(find.byTooltip('Edit text'), findsNothing);
      expect(terminal.attachments, isEmpty);
      expect(runtime.reads, ['docs/a.md']);

      await _tap(tester, find.text('Source'));
      expect(find.byType(MobileMarkdownDocument), findsNothing);
      expect(
        tester.widget<SelectableText>(find.byType(SelectableText)).data,
        _document,
      );
      expect(find.byType(Image), findsNothing);
      await _tap(tester, find.text('Preview'));
      expect(heading.hitTestable(), findsOneWidget);
      expect(runtime.reads, ['docs/a.md']);
      await _tap(tester, find.text('Terminal'));
      expect(find.byType(TerminalTabView), findsOneWidget);
      expect(terminal.attachments.single.tabId, 'term');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'desktop retarget and missing fragment cannot show previous document',
    (tester) async {
      final runtime = _Files();
      final terminal = await _mount(
        tester,
        runtime,
        _markdown('docs/a.md', fragment: '中文-setup'),
      );
      final container = ProviderScope.containerOf(
        tester.element(find.byType(WorkspaceTabsScreen)),
      );
      terminal.tabs = [
        _markdown('docs/b.md', fragment: 'missing'),
        fakeTab(id: 'term', title: 'Terminal'),
      ];
      container.invalidate(tabsControllerProvider('host-1', 'workspace-1'));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('markdown-saved-heading')),
        findsNothing,
      );
      expect(
        find.text('Saved heading is not present in this document.'),
        findsOneWidget,
      );
      expect(
        tester
            .widget<MobileMarkdownDocument>(find.byType(MobileMarkdownDocument))
            .source,
        '# Different file\nOther body.',
      );
      expect(runtime.reads, ['docs/a.md', 'docs/b.md']);
      expect(terminal.attachments, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('invalid Markdown path never reads another file', (tester) async {
    final runtime = _Files();
    await _mount(tester, runtime, _markdown('../outside.md'));
    expect(find.text('Invalid or unsupported Markdown tab.'), findsOneWidget);
    expect(runtime.reads, isEmpty);
    expect(find.byType(MobileMarkdownDocument), findsNothing);
  });

  testWidgets('binary or mismatched responses are not rendered as Markdown', (
    tester,
  ) async {
    final runtime = _Files()..binary = true;
    final terminal = await _mount(tester, runtime, _markdown('docs/a.md'));
    expect(find.text('The saved Markdown file is not text.'), findsOneWidget);
    expect(find.byType(Image), findsNothing);
    expect(find.byType(MobileMarkdownDocument), findsNothing);
    runtime.binary = false;
    runtime.wrongPath = true;
    await _tap(tester, find.byTooltip('File actions'));
    await _tap(tester, find.text('Reload file'));
    expect(find.textContaining('Host returned another file'), findsOneWidget);
    expect(find.byType(MobileMarkdownDocument), findsNothing);
    expect(runtime.reads, ['docs/a.md', 'docs/a.md']);
    expect(terminal.attachments, isEmpty);
    expect(tester.takeException(), isNull);
  });
}
