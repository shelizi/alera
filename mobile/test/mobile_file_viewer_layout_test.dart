import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Client implements MobileRuntimeClient {
  bool writable = true;
  int reads = 0;
  Completer<MobileWorkspaceFileRange>? pending;
  bool delay = false;

  @override
  bool get supportsWorkspaceTextEdit => writable;
  @override
  bool get supportsWorkspaceTextCreate => writable;
  @override
  bool get supportsWorkspaceTextRename => writable;
  @override
  bool get supportsWorkspaceTextMove => writable;
  @override
  bool get supportsWorkspaceTextTrash => writable;
  @override
  bool get supportsWorkspaceNativeTrash => false;
  @override
  bool get supportsWorkspaceCrossVolumeTrash => false;
  @override
  bool get supportsWorkspaceFileDiff => true;
  @override
  bool get supportsWorkspaceGitFileHistory => false;
  @override
  bool get supportsWorkspaceGitFileCompare => false;
  @override
  bool get supportsWorkspaceGitFileLatest => false;
  @override
  bool get supportsWorkspaceGitBlame => false;

  MobileWorkspaceFileRange range(String path) {
    final bytes = utf8.encode('# Heading\n\nReadable body.\n');
    return MobileWorkspaceFileRange(
      relativePath: path,
      offset: 0,
      nextOffset: bytes.length,
      totalBytes: bytes.length,
      mimeType: 'text/markdown',
      isText: true,
      bytes: bytes,
    );
  }

  @override
  Future<MobileWorkspaceFileRange> readWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    String? cwd,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  }) async {
    reads++;
    if (delay) return (pending = Completer<MobileWorkspaceFileRange>()).future;
    return range(relativePath);
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final _Client client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

const path = 'docs/agent-capability-matrix.md';

Future<void> _mount(WidgetTester tester, _Client client) async {
  tester.view.physicalSize = const Size(320, 640);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(client),
        ),
      ],
      child: const MaterialApp(
        home: WorkspaceFileViewerScreen(
          hostId: 'host',
          workspaceId: 'workspace',
          relativePath: path,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'compact viewer exposes text immediately and secondary actions only in menu',
    (tester) async {
      final client = _Client();
      await _mount(tester, client);
      final body = find.byType(SelectableText);
      expect(body, findsOneWidget);
      final top = tester.getTopLeft(body).dy;
      expect(top, lessThan(170));
      expect(find.byTooltip('Find in file'), findsOneWidget);
      expect(find.byTooltip('Edit text'), findsOneWidget);
      expect(find.text('Rename file'), findsNothing);
      expect(find.text('Move to folder'), findsNothing);
      expect(find.text('Move to recovery'), findsNothing);
      expect(find.text('Source'), findsOneWidget);
      await tester.tap(find.text('Source'));
      await tester.pumpAndSettle();
      expect(find.text('Preview'), findsOneWidget);
      expect(
        tester.widget<SelectableText>(body).data,
        '# Heading\n\nReadable body.\n',
      );
      expect(client.reads, 1);
      await tester.tap(find.byTooltip('File actions'));
      await tester.pumpAndSettle();
      expect(find.text('Rename file'), findsOneWidget);
      expect(find.text('Duplicate text file'), findsOneWidget);
      expect(find.text('Move to folder'), findsOneWidget);
      expect(find.text('Move to recovery'), findsOneWidget);
      expect(find.text('View Git Changes'), findsOneWidget);
      expect(find.text('Copy relative path'), findsOneWidget);
      client.delay = true;
      await tester.tap(find.text('Reload file'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(client.reads, 2);
      expect(find.byTooltip('Edit text'), findsNothing);
      expect(find.byTooltip('Find in file'), findsNothing);
      client.pending!.complete(client.range(path));
      await tester.pumpAndSettle();
      expect(find.byTooltip('Edit text'), findsOneWidget);
      expect(find.text('Preview'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('read-only host has no mutation actions', (tester) async {
    final client = _Client()..writable = false;
    await _mount(tester, client);
    expect(find.byTooltip('Edit text'), findsNothing);
    expect(find.byTooltip('Find in file'), findsOneWidget);
    await tester.tap(find.byTooltip('File actions'));
    await tester.pumpAndSettle();
    expect(find.text('Rename file'), findsNothing);
    expect(find.text('Duplicate text file'), findsNothing);
    expect(find.text('Move to folder'), findsNothing);
    expect(find.text('Move to recovery'), findsNothing);
    expect(find.text('Reload file'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
