import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:flutter/widgets.dart';

/// Around a Git view that only looks at a worktree, which may be another one
/// than the open one. Below it nothing changes the repository, a file, or what
/// the Workbench remembers, and differences open through [openDiff] instead of
/// in a tab of that worktree.
class WorkspaceGitReviewScope extends InheritedWidget {
  const WorkspaceGitReviewScope({
    super.key,
    required this.openDiff,
    required this.unchanged,
    required super.child,
  });
  final ValueChanged<WorkspaceTabRecord> openDiff;

  /// Shown when nothing waits for a commit.
  final Widget unchanged;

  /// Null in a tab of the Workbench. It never changes while a view lives, so
  /// nothing has to depend on it.
  static WorkspaceGitReviewScope? maybeOf(BuildContext context) =>
      context.getInheritedWidgetOfExactType<WorkspaceGitReviewScope>();

  @override
  bool updateShouldNotify(WorkspaceGitReviewScope oldWidget) => false;
}
