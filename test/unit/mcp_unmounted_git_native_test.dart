import 'dart:io';

import 'package:alera/src/features/workbench/application/mcp_unmounted_git.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/rust/frb_generated.dart';
import 'package:alera/src/shared/infra/git/rust_git_backend.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

/// Opt-in native acceptance with the Alera Git FFI DLL and an isolated Git
/// fixture. Never operates on the user's actual repository.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final dll = Platform.environment['ALERA_NATIVE_GIT_TEST_DLL'];
  test(
    'native Git history and pinned diff continue beyond initial batches',
    () async {
      final dllPath = dll!;
      expect(
        File(dllPath).existsSync(),
        isTrue,
        reason: 'Alera native Git DLL must exist',
      );
      await RustLib.init(externalLibrary: ExternalLibrary.open(dllPath));
      final root = await Directory.systemTemp.createTemp(
        'alera-mcp-native-git-',
      );
      try {
        final hooks = await Directory(p.join(root.path, 'empty-hooks'))
            .create();
        Future<String> git(List<String> args) async {
          final result = await Process.run('git', [
            '-c',
            'user.name=MCP fixture',
            '-c',
            'user.email=fixture@example.invalid',
            '-c',
            'commit.gpgsign=false',
            '-c',
            'core.autocrlf=false',
            '-c',
            'core.hooksPath=${hooks.path}',
            ...args,
          ], workingDirectory: root.path);
          expect(
            result.exitCode,
            0,
            reason: 'git ${args.first}: ${result.stderr}',
          );
          return (result.stdout as String).trim();
        }

        await git(['init', '-b', 'main']);
        final files = List.generate(
          27,
          (i) => 'file${i.toString().padLeft(2, '0')}.txt',
        );
        for (final path in files) {
          await File(p.join(root.path, path)).writeAsString('original\n');
        }
        await git(['add', '--', ...files]);
        await git(['commit', '-m', 'oldest native history needle']);
        final oldest = await git(['rev-parse', 'HEAD']);
        for (var i = 0; i < 33; i++) {
          await File(p.join(root.path, 'history.txt'))
              .writeAsString('history $i\n');
          await git(['add', '--', 'history.txt']);
          await git(['commit', '-m', 'ordinary history $i']);
        }
        final base = await git(['rev-parse', 'HEAD']);
        for (final path in files) {
          await File(p.join(root.path, path)).writeAsString(
            path == files[22] ? 'late native diff needle\n' : 'changed\n',
          );
        }
        await git(['add', '--', ...files]);
        await git(['commit', '-m', 'change many files']);
        final head = await git(['rev-parse', 'HEAD']);
        final now = DateTime(2026);
        final workspace = Workspace(
          id: 'w',
          projectId: 'p',
          name: 'native fixture',
          path: root.path,
          createdAt: now,
          updatedAt: now,
          kind: .main,
          status: .active,
        );
        WorkspaceTabRecord tab(
          WorkspaceTabKind kind,
          Map<String, Object?> payload,
        ) => WorkspaceTabRecord(
          id: 'tab',
          workspaceId: 'w',
          kind: kind,
          title: 'fixture',
          createdAt: now,
          updatedAt: now,
          payload: payload,
        );
        const backend = RustGitBackend();
        final historyTab = tab(.gitHistory, {});
        var cursor = 'start';
        var count = 0;
        Map<String, Object?>? match;
        for (var i = 0; i < 3; i++) {
          final result = await searchUnmountedGitHistoryBatch(
            workspace: workspace,
            tab: historyTab,
            backend: backend,
            prefs: WorkbenchViewPrefs.defaults,
            isCurrent: () => true,
            windowId: 'native',
            query: 'oldest native history needle',
            cursor: cursor,
          );
          expect(
            result,
            isNotNull,
            reason: 'real Git history continuation must be available',
          );
          count += result!['scannedUnits'] as int;
          if (result['found'] == true) {
            match = result;
            break;
          }
          cursor = result['nextGitCursor'] as String;
        }
        expect(count, 35);
        expect(match?['commitId'], oldest);
        final diffTab = tab(.gitDiff, {
          workspaceTabGitDiffSourcePayloadKey: 'branchCompare',
          workspaceTabGitDiffCommitOidPayloadKey: head,
          workspaceTabGitDiffParentOidPayloadKey: base,
        });
        cursor = 'start';
        count = 0;
        match = null;
        for (var i = 0; i < 5; i++) {
          final result = await searchUnmountedGitDiffBatch(
            workspace: workspace,
            tab: diffTab,
            backend: backend,
            prefs: WorkbenchViewPrefs.defaults,
            isCurrent: () => true,
            windowId: 'native',
            query: 'late native diff needle',
            cursor: cursor,
          );
          expect(
            result,
            isNotNull,
            reason: 'real pinned Git Diff continuation must be available',
          );
          expect(result!['incompleteUnits'], 0);
          count += result['scannedUnits'] as int;
          if (result['found'] == true) {
            match = result;
            break;
          }
          cursor = result['nextGitDiffCursor'] as String;
        }
        expect(count, 23);
        expect(match?['filePath'], files[22]);
        expect(await git(['rev-parse', 'HEAD']), head);
        expect(await git(['status', '--porcelain']), isEmpty);
      } finally {
        await root.delete(recursive: true);
      }
    },
    skip: dll == null || dll.isEmpty
        ? 'Set ALERA_NATIVE_GIT_TEST_DLL to the built Alera native library.'
        : false,
  );
}
