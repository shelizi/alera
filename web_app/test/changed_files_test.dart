import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/domain/changed_files.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('each file is listed once per comparison it has', () {
    MobileWorkspaceGitStatusEntry file(
      String path, {
      bool staged = false,
      bool unstaged = false,
      bool untracked = false,
    }) => .new(
      relativePath: path,
      status: 'modified',
      staged: staged,
      unstaged: unstaged,
      untracked: untracked,
    );
    final rows = changedFiles([
      file('new', unstaged: true, untracked: true),
      file('both', staged: true, unstaged: true),
      file('staged', staged: true),
      file('unflagged'),
    ]);
    expect(
      [for (final (item, area) in rows) '${item.relativePath} ${area.name}'],
      [
        'new untracked',
        'both unstaged',
        'both staged',
        'staged staged',
        'unflagged unstaged',
      ],
    );
  });
}
