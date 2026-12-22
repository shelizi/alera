import 'package:alera/src/app/providers.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_pdf_preview.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_native_document_preview.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import '../unit/fake_git_backend.dart';

void main() {
  test(
    'recognizes native-previewable document formats for git diff fallback',
    () {
      for (final path in const <String>[
        'docs/spec.docx',
        'docs/legacy.doc',
        'sheets/budget.xlsx',
        'decks/launch.pptx',
        'docs/notes.odt',
        'docs/memo.rtf',
      ]) {
        expect(
          workspaceGitDiffNativePreviewDocumentPath(path),
          isTrue,
          reason: path,
        );
      }
      for (final path in const <String>[
        'assets/blob.bin',
        'docs/report.pdf',
        'assets/logo.png',
        'README.md',
      ]) {
        expect(
          workspaceGitDiffNativePreviewDocumentPath(path),
          isFalse,
          reason: path,
        );
      }
    },
  );

  testWidgets(
    'modified binary PDF diff mounts PDF preview and reads new side',
    (tester) async {
      final backend = FakeGitBackend()
        ..gitDiffResult = const GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'docs/report.pdf',
              area: .unstaged,
              status: .modified,
              lines: <GitDiffLine>[],
              isBinary: true,
            ),
          ],
        );

      await _pumpDiffSurface(
        tester,
        backend: backend,
        filePath: 'docs/report.pdf',
      );
      await tester.pumpAndSettle();

      expect(find.byType(WorkspaceGitDiffPdfPreview), findsOneWidget);
      final sideCalls = backend.calls
          .where((call) => call.method == 'diffBlobBytes')
          .toList();
      expect(sideCalls, hasLength(1));
      expect(sideCalls.single.args['filePath'], 'docs/report.pdf');
      expect(sideCalls.single.args['oldSide'], isFalse);
      expect(sideCalls.single.args['area'], GitChangeArea.unstaged);
      expect(find.text('Binary file diff is not shown.'), findsOneWidget);
    },
  );

  testWidgets('deleted binary PDF diff reads old side for preview', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'docs/removed.pdf',
            area: .unstaged,
            status: .deleted,
            lines: <GitDiffLine>[],
            isBinary: true,
          ),
        ],
      );

    await _pumpDiffSurface(
      tester,
      backend: backend,
      filePath: 'docs/removed.pdf',
    );
    await tester.pumpAndSettle();

    expect(find.byType(WorkspaceGitDiffPdfPreview), findsOneWidget);
    final sideCalls = backend.calls
        .where((call) => call.method == 'diffBlobBytes')
        .toList();
    expect(sideCalls, hasLength(1));
    expect(sideCalls.single.args['oldSide'], isTrue);
  });

  testWidgets('commit PDF diff requests commit blob bytes', (tester) async {
    final backend = FakeGitBackend()
      ..gitCommitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'docs/spec.pdf',
            area: .staged,
            status: .modified,
            lines: <GitDiffLine>[],
            isBinary: true,
          ),
        ],
      );

    await _pumpDiffSurface(
      tester,
      backend: backend,
      filePath: 'docs/spec.pdf',
      source: .commit,
      commitOid: 'abc1234',
      parentOid: 'def5678',
    );
    await tester.pumpAndSettle();

    expect(find.byType(WorkspaceGitDiffPdfPreview), findsOneWidget);
    final sideCalls = backend.calls
        .where((call) => call.method == 'diffBlobBytes')
        .toList();
    expect(sideCalls, hasLength(1));
    expect(sideCalls.single.args['commitOid'], 'abc1234');
    expect(sideCalls.single.args['parentOid'], 'def5678');
    expect(sideCalls.single.args['area'], isNull);
    expect(sideCalls.single.args['oldSide'], isFalse);
  });

  testWidgets('working-tree binary DOCX diff mounts native document preview', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'docs/proposal.docx',
            area: .unstaged,
            status: .modified,
            lines: <GitDiffLine>[],
            isBinary: true,
          ),
        ],
      );

    await _pumpDiffSurface(
      tester,
      backend: backend,
      filePath: 'docs/proposal.docx',
    );
    await tester.pump();
    await tester.pump();

    final preview = tester.widget<WorkspaceNativeDocumentPreview>(
      find.byType(WorkspaceNativeDocumentPreview),
    );
    expect(preview.root, '/tmp/project');
    expect(preview.relativePath, 'docs/proposal.docx');
  });

  testWidgets('deleted or commit DOCX diff keeps binary banner', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitDiffResult = const GitDiffResult(
        files: <GitDiffFile>[
          GitDiffFile(
            path: 'docs/deleted.docx',
            area: .unstaged,
            status: .deleted,
            lines: <GitDiffLine>[],
            isBinary: true,
          ),
        ],
      );

    await _pumpDiffSurface(
      tester,
      backend: backend,
      filePath: 'docs/deleted.docx',
    );
    await tester.pumpAndSettle();

    expect(find.byType(WorkspaceNativeDocumentPreview), findsNothing);
    expect(find.text('Binary file diff is not shown.'), findsOneWidget);
  });
}

Future<void> _pumpDiffSurface(
  WidgetTester tester, {
  required FakeGitBackend backend,
  required String filePath,
  GitChangeArea? area = GitChangeArea.unstaged,
  WorkspaceGitDiffSource source = WorkspaceGitDiffSource.workingTree,
  String? commitOid,
  String? parentOid,
}) async {
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        workspaceFileServiceProvider.overrideWithValue(
          _MissingWorkspaceFileService(),
        ),
      ],
      child: MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 900,
            height: 600,
            child: WorkspaceGitDiffSurface(
              workspace: _workspace(),
              tab: _diffTab(
                filePath: filePath,
                area: area,
                source: source,
                commitOid: commitOid,
                parentOid: parentOid,
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

Workspace _workspace() {
  final now = DateTime.utc(2026, 6, 6);
  return Workspace(
    id: 'workspace-1',
    projectId: 'project-1',
    name: 'Main',
    path: '/tmp/project',
    createdAt: now,
    updatedAt: now,
    kind: .main,
    status: .active,
  );
}

WorkspaceTabRecord _diffTab({
  required String filePath,
  GitChangeArea? area,
  WorkspaceGitDiffSource source = WorkspaceGitDiffSource.workingTree,
  String? commitOid,
  String? parentOid,
}) {
  final now = DateTime.utc(2026, 6, 6);
  final payload = <String, Object?>{
    workspaceTabGitDiffSourcePayloadKey: source.key,
    workspaceTabGitDiffScopePayloadKey: WorkspaceGitDiffScope.file.key,
    workspaceTabFilePathPayloadKey: filePath,
  };
  if (area != null) {
    payload[workspaceTabGitDiffAreaPayloadKey] = area.key;
  }
  if (commitOid != null) {
    payload[workspaceTabGitDiffCommitOidPayloadKey] = commitOid;
  }
  if (parentOid != null) {
    payload[workspaceTabGitDiffParentOidPayloadKey] = parentOid;
  }
  return WorkspaceTabRecord(
    id: 'tab-1',
    workspaceId: 'workspace-1',
    kind: .gitDiff,
    title: 'diff',
    payload: payload,
    createdAt: now,
    updatedAt: now,
  );
}

class _MissingWorkspaceFileService extends WorkspaceFileService {
  @override
  Future<ResolvedWorkspaceFile> resolveWorkspaceFilePath({
    required String workspacePath,
    required String relativePath,
  }) async {
    throw StateError('missing file in test');
  }
}
