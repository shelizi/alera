import 'package:alera/src/features/workbench/application/mcp_git_diff_snapshot.dart';
import 'package:alera/src/features/workbench/application/mcp_editor_snapshot.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('only exact current registered Diff owner is readable', () {
    final registry = McpGitDiffRegistry();
    final owner = Object();
    final another = Object();
    String? current = 'original patch';
    registry.register('workspace', 'tab', owner, () => current);
    expect(registry.snapshot('workspace', 'tab')?.text, 'original patch');
    expect(registry.snapshot('other', 'tab'), isNull);
    current = null;
    expect(registry.snapshot('workspace', 'tab'), isNull);
    current = 'loaded new patch';
    registry.register('workspace', 'tab', another, () => 'ambiguous');
    expect(registry.snapshot('workspace', 'tab'), isNull);
    registry.unregister('workspace', 'tab', another);
    expect(registry.snapshot('workspace', 'tab')?.text, 'loaded new patch');
    registry.unregister('workspace', 'tab', owner);
    expect(registry.snapshot('workspace', 'tab'), isNull);
  });
  test('loaded patch preserves file names, deletions, additions and incomplete status', () {
    final text = projectMcpGitDiff(
      const GitDiffResult(
        truncated: true,
        files: [
          GitDiffFile(
            path: 'src/main.rs',
            oldPath: 'src/old.rs',
            area: GitChangeArea.staged,
            status: GitChangeStatus.renamed,
            truncated: true,
            lines: [
              GitDiffLine.deletion('-舊內容'),
              GitDiffLine.addition('+新內容😀'),
            ],
          ),
        ],
      ),
    )!;
    expect(text, contains('File: src/main.rs [staged]'));
    expect(text, contains('Old path: src/old.rs'));
    expect(text, contains('-舊內容'));
    expect(text, contains('+新內容😀'));
    expect(text, contains('preview truncated'));
    final hit = inspectMcpEditorText(
      text: text,
      dirty: false,
      action: 'search_editor_tab',
      arguments: {'query': '新內容😀'},
    );
    expect(hit?['found'], isTrue);
    expect(hit?['dirty'], isFalse);
  });
}
