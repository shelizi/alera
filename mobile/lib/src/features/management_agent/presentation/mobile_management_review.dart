import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_diff_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_compare_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// A whole page that looks at a worktree. Going back is back in the chat.
Route<void> mobileManagementReviewRoute({
  required String hostId,
  required ManagementAgentClient client,
  required ManagementReviewTarget target,
  required ManagementReviewView view,
  Future<bool> Function(ManagementReview review)? openWorktree,
}) => MaterialPageRoute<void>(
  builder: (context) => Scaffold(
    appBar: AppBar(
      title: ManagementText(
        view == ManagementReviewView.graph ? 'Git Graph' : 'View Changes',
      ),
    ),
    body: SafeArea(
      top: false,
      child: ManagementReviewPage(
        client: client,
        target: target,
        view: view,
        touch: true,
        openWorktree: openWorktree,
        branchChanges: (_, review, refreshed) => WorkspaceGitCompareScreen(
          key: ValueKey(('branch', refreshed)),
          hostId: hostId,
          workspaceId: review.workspaceId,
          baseCommit: review.mergeBase,
          targetCommit: review.head!,
          embedded: true,
        ),
        uncommitted: (_, review, refreshed) => _Uncommitted(
          key: ValueKey(('uncommitted', refreshed)),
          hostId: hostId,
          workspaceId: review.workspaceId,
        ),
        graph: (_, review, refreshed) => WorkspaceGitHistoryScreen(
          key: ValueKey(('graph', refreshed)),
          hostId: hostId,
          workspaceId: review.workspaceId,
          workspaceName: review.workspaceName,
          embedded: true,
          readOnly: true,
        ),
      ),
    ),
  ),
);

typedef _Change = ({
  MobileWorkspaceGitStatusEntry file,
  MobileGitDiffArea area,
});

/// The changes that are not committed. Staging them is left to the worktree.
class _Uncommitted extends ConsumerStatefulWidget {
  const _Uncommitted({
    super.key,
    required this.hostId,
    required this.workspaceId,
  });
  final String hostId;
  final String workspaceId;

  @override
  ConsumerState<_Uncommitted> createState() => _UncommittedState();
}

class _UncommittedState extends ConsumerState<_Uncommitted> {
  late final Future<({List<_Change> changes, bool truncated})> _status =
      _read();

  Future<({List<_Change> changes, bool truncated})> _read() async {
    final client = await ref.read(
      hostConnectionControllerProvider(widget.hostId).future,
    );
    final status = await client.loadLongWorkspaceGitStatus(widget.workspaceId);
    return (
      truncated: status.truncated,
      changes: [
        for (final file in status.items) ...[
          if (file.staged) (file: file, area: MobileGitDiffArea.staged),
          if (file.untracked)
            (file: file, area: MobileGitDiffArea.untracked)
          else if (file.unstaged || !file.staged)
            (file: file, area: MobileGitDiffArea.unstaged),
        ],
      ],
    );
  }

  void _open(_Change change) => Navigator.of(context).push(
    MaterialPageRoute<void>(
      builder: (_) => WorkspaceFileDiffScreen(
        hostId: widget.hostId,
        workspaceId: widget.workspaceId,
        relativePath: change.file.relativePath,
        area: change.area,
        readOnly: true,
      ),
    ),
  );

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _status,
    builder: (context, read) {
      if (read.hasError) {
        return const _Note('The worktree could not be read.');
      }
      final status = read.data;
      if (status == null) {
        return const Center(child: CircularProgressIndicator());
      }
      if (status.changes.isEmpty) {
        return const _Note('There are no uncommitted changes.');
      }
      return ListView.builder(
        itemCount: status.changes.length + (status.truncated ? 1 : 0),
        itemBuilder: (context, index) {
          if (index == status.changes.length) {
            return const _Note('Only the first changed files are shown.');
          }
          final change = status.changes[index];
          return ListTile(
            leading: Icon(_icon(change.file)),
            title: Text(
              change.file.relativePath,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
            subtitle: ManagementText(change.area.label),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => _open(change),
          );
        },
      );
    },
  );

  IconData _icon(MobileWorkspaceGitStatusEntry file) => file.untracked
      ? Icons.add_circle_outline
      : switch (file.status) {
          'added' => Icons.add_circle_outline,
          'deleted' => Icons.remove_circle_outline,
          'renamed' => Icons.drive_file_rename_outline,
          'conflict' => Icons.warning_amber_outlined,
          _ => Icons.difference_outlined,
        };
}

class _Note extends StatelessWidget {
  const _Note(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(AleraTokens.space24),
      child: ManagementText(text, textAlign: TextAlign.center),
    ),
  );
}
