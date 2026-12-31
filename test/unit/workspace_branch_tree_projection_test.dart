import 'package:alera/src/features/shell/presentation/workspace_branch_tree_projection.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('projects nested branch names without losing their full paths', () {
    final rows = buildWorkspaceBranchTreeRows(<String>[
      'feature/auth/login',
      'feature/docs',
    ]);

    expect(
      rows
          .map((row) => (row.segment, row.fullPath, row.branch, row.depth))
          .toList(),
      <(String, String, String?, int)>[
        ('feature', 'feature', null, 0),
        ('auth', 'feature/auth', null, 1),
        ('login', 'feature/auth/login', 'feature/auth/login', 2),
        ('docs', 'feature/docs', 'feature/docs', 1),
      ],
    );
  });
}
