import 'package:alera/src/features/workbench/application/mcp_git_diff_snapshot.dart';
import 'package:alera/src/features/workbench/application/mcp_editor_snapshot.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('branch projection includes current and cached patches and unloaded names only', () {
    const comparison = GitCommitCompareResult(
      summary: GitCommitCompareSummary(
        commitOid: 'head',
        parentOid: 'base',
        compareRef: 'head',
        baseRef: 'base',
        changedFiles: 3,
        status: .ready,
      ),
      entries: [
        GitCommitChangeEntry(path: 'selected.rs', status: .modified),
        GitCommitChangeEntry(path: 'cached.rs', status: .modified),
        GitCommitChangeEntry(
          path: 'unloaded.rs',
          oldPath: 'prior.rs',
          status: .renamed,
        ),
      ],
    );
    GitDiffResult patch(String path, String text) => GitDiffResult(
      files: [
        GitDiffFile(
          path: path,
          area: .staged,
          status: .modified,
          lines: [GitDiffLine.addition(text)],
        ),
      ],
    );
    final text = projectMcpBranchDiff(
      comparison: comparison,
      selectedKey: ('selected.rs', null),
      selected: patch('selected.rs', '+current selected'),
      resident: {
        ('selected.rs', null): patch('selected.rs', '+stale selected'),
        ('cached.rs', null): patch('cached.rs', '+cached unique change'),
        ('foreign.rs', null): patch('foreign.rs', '+foreign hidden text'),
      },
    )!;
    expect(text, contains('current selected'));
    expect(text, isNot(contains('stale selected')));
    expect(text, contains('cached unique change'));
    expect(text, contains('prior.rs -> unloaded.rs [preview not included]'));
    expect(text, isNot(contains('foreign hidden text')));
    expect(
      inspectMcpEditorText(
        text: text,
        dirty: false,
        action: 'search_editor_tab',
        arguments: {'query': 'cached unique change'},
      )?['found'],
      isTrue,
    );
  });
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
