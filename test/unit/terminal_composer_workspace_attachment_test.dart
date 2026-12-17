import 'dart:async';

import 'package:alera/src/app/providers.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_launcher.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_launch_result.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_file_open_coordinator.dart';
import 'package:alera/src/features/workbench/application/workspace_file_open_coordinator_provider.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/terminal_composer_workspace_file_opener.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:alera/src/features/workbench/application/terminal_composer_workspace_attachment.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  for (final platform in [TargetPlatform.windows, TargetPlatform.macOS]) {
    testWidgets(
      'terminal attachment keeps split modifier after asynchronous validation on $platform',
      (tester) async {
        final workspace = Workspace(
          id: 'ws',
          projectId: 'project',
          name: 'Main',
          path: p.absolute('workspace'),
          createdAt: DateTime.utc(2026),
          updatedAt: DateTime.utc(2026),
          kind: .main,
          status: .active,
        );
        final files = _FakeWorkspaceFileService();
        final controller = _TerminalAttachmentController(workspace);
        final external = _TerminalAttachmentExternalLauncher();
        late Future<bool> opened;
        await tester.pumpWidget(
          ProviderScope(
            overrides: [
              workbenchControllerProvider.overrideWith(() => controller),
              workspaceFileServiceProvider.overrideWithValue(files),
              workspaceFileOpenCoordinatorProvider.overrideWithValue(
                WorkspaceFileOpenCoordinator(
                  externalEditorLauncher: external,
                  defaultTargetReader: () => CodeOpenTarget.external,
                ),
              ),
            ],
            child: MaterialApp(
              theme: ThemeData(platform: platform),
              home: Scaffold(
                body: Consumer(
                  builder: (context, ref, _) => TextButton(
                    onPressed: () {
                      opened = openTerminalComposerWorkspaceFile(
                        ref,
                        workspace.id,
                        p.join(workspace.path, 'lib', 'main.dart'),
                        originTabId: 'terminal-id',
                      );
                    },
                    child: const Text('Open attachment'),
                  ),
                ),
              ),
            ),
          ),
        );
        await tester.tap(find.text('Open attachment'));
        await tester.pump();
        expect(await opened, isTrue);
        expect(external.opened, 1);
        final gate = Completer<void>();
        files.readGate = gate;
        final modifier = platform == TargetPlatform.macOS
            ? LogicalKeyboardKey.metaLeft
            : LogicalKeyboardKey.controlLeft;
        await tester.sendKeyDownEvent(modifier);
        await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
        await tester.tap(find.text('Open attachment'));
        await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
        await tester.sendKeyUpEvent(modifier);
        expect(controller.openedBeside, isEmpty);
        gate.complete();
        await tester.pump();
        expect(await opened, isTrue);
        expect(external.opened, 1);
        expect(controller.openedBeside, [
          (path: p.join('lib', 'main.dart'), origin: 'terminal-id'),
        ]);
      },
    );
  }
  test('opens supported workspace text files inside Alera', () async {
    final files = _FakeWorkspaceFileService();
    final opened = <String>[];
    final workspacePath = p.absolute('workspace');

    final handled = await openTerminalComposerWorkspaceAttachment(
      workspacePath: workspacePath,
      filePath: p.join(workspacePath, 'lib', 'main.dart'),
      workspaceFiles: files,
      openFile: (relativePath) async => opened.add(relativePath),
    );

    expect(handled, isTrue);
    expect(files.readTextPaths, <String>[p.join('lib', 'main.dart')]);
    expect(files.resolvedPaths, isEmpty);
    expect(opened, <String>[p.join('lib', 'main.dart')]);
  });

  test('resolves supported workspace previews before opening them', () async {
    final files = _FakeWorkspaceFileService();
    final opened = <String>[];
    final workspacePath = p.absolute('workspace');

    final handled = await openTerminalComposerWorkspaceAttachment(
      workspacePath: workspacePath,
      filePath: p.join(workspacePath, 'assets', 'image.png'),
      workspaceFiles: files,
      openFile: (relativePath) async => opened.add(relativePath),
    );

    expect(handled, isTrue);
    expect(files.resolvedPaths, <String>[p.join('assets', 'image.png')]);
    expect(files.readTextPaths, isEmpty);
    expect(opened, <String>[p.join('assets', 'image.png')]);
  });

  test('leaves outside and unsupported files to the system launcher', () async {
    final files = _FakeWorkspaceFileService(unsupportedText: true);
    final opened = <String>[];
    final workspacePath = p.absolute('workspace');

    final outside = await openTerminalComposerWorkspaceAttachment(
      workspacePath: workspacePath,
      filePath: p.join(p.dirname(workspacePath), 'elsewhere', 'report.txt'),
      workspaceFiles: files,
      openFile: (relativePath) async => opened.add(relativePath),
    );
    final unsupported = await openTerminalComposerWorkspaceAttachment(
      workspacePath: workspacePath,
      filePath: p.join(workspacePath, 'archive.bin'),
      workspaceFiles: files,
      openFile: (relativePath) async => opened.add(relativePath),
    );

    expect(outside, isFalse);
    expect(unsupported, isFalse);
    expect(opened, isEmpty);
  });
}

class _FakeWorkspaceFileService({final bool unsupportedText = false})
    extends WorkspaceFileService {
  final List<String> readTextPaths = <String>[];
  final List<String> resolvedPaths = <String>[];
  Completer<void>? readGate;

  @override
  Future<native.WorkspaceTextFile> readTextFile({
    required String workspacePath,
    required String relativePath,
  }) async {
    readTextPaths.add(relativePath);
    await readGate?.future;
    if (unsupportedText) {
      throw const native.WorkspaceFileError(
        kind: native.WorkspaceFileErrorKind.unsupported,
        context: 'binary file',
      );
    }
    return native.WorkspaceTextFile(
      content: 'text',
      contentToken: 'token',
      modifiedMillis: 0,
      size: .from(4),
    );
  }

  @override
  Future<ResolvedWorkspaceFile> resolveWorkspaceFilePath({
    required String workspacePath,
    required String relativePath,
  }) async {
    resolvedPaths.add(relativePath);
    return ResolvedWorkspaceFile(
      path: p.join(workspacePath, relativePath),
      modifiedMicros: 0,
      length: 1,
    );
  }
}

class _TerminalAttachmentController extends WorkbenchController {
  _TerminalAttachmentController(this.workspace);
  final Workspace workspace;
  final openedBeside = <({String path, String? origin})>[];
  @override
  WorkbenchState build() => WorkbenchState(
    workspacesByProject: {
      workspace.projectId: [workspace],
    },
    activeWorkspaceId: workspace.id,
  );
  @override
  Future<WorkspaceTabRecord> openFileTabBeside({
    required Workspace workspace,
    required String relativePath,
    bool preview = false,
    String? originTabId,
  }) async {
    openedBeside.add((path: relativePath, origin: originTabId));
    return WorkspaceTabRecord(
      id: 'file',
      workspaceId: workspace.id,
      kind: .editor,
      title: relativePath,
      createdAt: DateTime.utc(2026),
      updatedAt: DateTime.utc(2026),
    );
  }
}

class _TerminalAttachmentExternalLauncher implements ExternalEditorLauncher {
  int opened = 0;
  @override
  Future<ExternalEditorLaunchResult> openFile(
    ExternalEditorOpenRequest request,
  ) async {
    opened++;
    return const ExternalEditorLaunchResult(ok: true);
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}
