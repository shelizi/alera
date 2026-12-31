import 'package:alera_shared/workspace_branch_removal.dart';
import 'package:test/test.dart';

void main() {
  test('parses an unmerged branch refusal with an optional commit count', () {
    final refusal = WorkspaceBranchNotMergedException.fromConflict(
      'workspaceBranchNotMerged',
      <String, Object?>{'branch': 'feat/x', 'tip': 'abc', 'commits': 2},
    );

    expect(refusal?.branch, 'feat/x');
    expect(refusal?.tip, 'abc');
    expect(refusal?.commits, 2);
    expect(refusal.toString(), 'Branch "feat/x" is not merged');
  });

  test('ignores other refusal codes and malformed branch details', () {
    expect(
      WorkspaceBranchNotMergedException.fromConflict('other', const {}),
      isNull,
    );
    expect(
      WorkspaceBranchNotMergedException.fromConflict(
        'workspaceBranchNotMerged',
        <String, Object?>{'branch': 1, 'tip': 'abc'},
      ),
      isNull,
    );
  });

  test('omits the commit count when the runtime cannot tell', () {
    final refusal = WorkspaceBranchNotMergedException.fromConflict(
      'workspaceBranchNotMerged',
      <String, Object?>{'branch': 'feat/x', 'tip': 'abc'},
    );

    expect(refusal?.commits, isNull);
  });
}
