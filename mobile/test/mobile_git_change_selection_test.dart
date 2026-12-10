import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_change_selection.dart';
import 'package:flutter_test/flutter_test.dart';

const both = MobileWorkspaceGitStatusEntry(
  relativePath: 'both.dart',
  status: 'modified',
  staged: true,
  unstaged: true,
);
const untracked = MobileWorkspaceGitStatusEntry(
  relativePath: 'new.dart',
  status: 'added',
  untracked: true,
);
const conflict = MobileWorkspaceGitStatusEntry(
  relativePath: 'conflict.dart',
  status: 'conflict',
  staged: true,
  unstaged: true,
);
const renamed = MobileWorkspaceGitStatusEntry(
  relativePath: 'renamed.dart',
  status: 'renamed',
  staged: true,
  unstaged: true,
);
MobileWorkspaceGitStatus status(List<MobileWorkspaceGitStatusEntry> entries) =>
    MobileWorkspaceGitStatus(items: entries, truncated: false);

void main() {
  test(
    'eligibility is area-specific and excludes conflicted or renamed paths',
    () {
      expect(isSelectableGitChange(both, true), isTrue);
      expect(isSelectableGitChange(both, false), isTrue);
      expect(isSelectableGitChange(untracked, true), isTrue);
      expect(isSelectableGitChange(untracked, false), isFalse);
      for (final item in [conflict, renamed]) {
        expect(isSelectableGitChange(item, true), isFalse);
        expect(isSelectableGitChange(item, false), isFalse);
      }
    },
  );

  test('batch validation matches exact selected identity and flags', () {
    final current = status([both, untracked, conflict]);
    expect(
      matchesGitBatchSelection([both, untracked], current, stage: true),
      isTrue,
    );
    expect(matchesGitBatchSelection([both], current, stage: false), isTrue);
    expect(
      matchesGitBatchSelection([untracked], current, stage: false),
      isFalse,
    );
    expect(matchesGitBatchSelection([conflict], current, stage: true), isFalse);
    expect(
      matchesGitBatchSelection([both, both], current, stage: true),
      isFalse,
    );
    expect(matchesGitBatchSelection([], current, stage: true), isFalse);
    expect(
      matchesGitBatchSelection([both], status([both, both]), stage: true),
      isFalse,
    );
    expect(
      matchesGitBatchSelection([both, untracked], status([both]), stage: true),
      isFalse,
    );
    const changed = MobileWorkspaceGitStatusEntry(
      relativePath: 'both.dart',
      status: 'modified',
      unstaged: true,
    );
    expect(
      matchesGitBatchSelection([both], status([changed]), stage: true),
      isFalse,
    );
  });
}
