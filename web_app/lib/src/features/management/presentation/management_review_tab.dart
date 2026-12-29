import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branches.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/domain/changed_files.dart';
import 'package:alera_web/src/features/workbench/domain/source_control.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/change_list.dart';
import 'package:alera_web/src/features/workbench/presentation/changes_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_graph_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/committed_changes_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/document_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/files_beside_changes.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// A tab beside the chat that looks at a worktree. The open one stays open.
ManagementOpenFile managementReviewTab({
  required String runtimeId,
  required ManagementAgentClient client,
  required ManagementReviewTarget target,
  required ManagementReviewView view,
  required void Function(String workspaceId) openWorkspace,
}) {
  final id = 'review:${view.name}:${target.id}';
  return ManagementOpenFile(
    id: id,
    name: target.workspaceName.isEmpty ? 'Git' : target.workspaceName,
    icon: switch (view) {
      .changes => LucideIcons.gitCompareArrows,
      .graph => LucideIcons.gitGraph,
    },
    view: _ReviewPage(
      key: ValueKey(id),
      runtimeId: runtimeId,
      client: client,
      target: target,
      view: view,
      openWorkspace: openWorkspace,
    ),
  );
}

class const _ReviewPage({
  super.key,
  required final String runtimeId,
  required final ManagementAgentClient client,
  required final ManagementReviewTarget target,
  required final ManagementReviewView view,
  required final void Function(String workspaceId) openWorkspace,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) => ManagementReviewPage(
    client: client,
    target: target,
    view: view,
    touch: isTouchDevice,
    onRefresh: () {
      refreshWorkspaceFiles(ref.invalidate);
      ref
        ..invalidate(workspaceHistoryProvider)
        ..invalidate(branchNamesProvider);
    },
    branchChanges: (_, review, refreshed) => CommittedChangesPane(
      key: ValueKey(('branch', refreshed)),
      runtimeId: runtimeId,
      workspaceId: review.workspaceId,
      document: .comparison(
        base: review.baseName ?? '',
        head: review.branch ?? review.head!.substring(0, 7),
        commit: review.head!,
        baseCommit: review.mergeBase!,
      ),
      onOpen: (_) {},
      readOnly: true,
    ),
    uncommitted: (_, review, refreshed) => _Uncommitted(
      key: ValueKey(('uncommitted', refreshed)),
      runtimeId: runtimeId,
      workspaceId: review.workspaceId,
    ),
    graph: (_, review, refreshed) => CommitGraphPane(
      key: ValueKey(('graph', refreshed)),
      runtimeId: runtimeId,
      workspaceId: review.workspaceId,
      onOpen: (document) => ref
          .read(openChatsProvider(runtimeId).notifier)
          .openFile(_commitTab(runtimeId, review, document)),
      readOnly: true,
    ),
    openWorktree: (review) async {
      final catalog = await ref.read(hostCatalogProvider(runtimeId).future);
      final workspace = catalog.workspace(review.workspaceId);
      // Another worktree may have taken its place.
      if (workspace == null ||
          workspace.isArchived ||
          (workspace.instanceId != null &&
              review.workspaceInstanceId.isNotEmpty &&
              workspace.instanceId != review.workspaceInstanceId)) {
        return false;
      }
      openWorkspace(review.workspaceId);
      return true;
    },
  );
}

/// A commit, or a comparison, chosen in the graph of a review.
ManagementOpenFile _commitTab(
  String runtimeId,
  ManagementReview review,
  WorkbenchDocument document,
) {
  final place = managementPlaceText(
    project: review.projectName,
    worktree: review.workspaceName,
    branch: review.branch,
  );
  final commit = document.commit!;
  return ManagementOpenFile(
    id: 'review-commit:${review.workspaceId}:${document.baseCommit}:$commit',
    name: document.comparedHead ?? commit.substring(0, 7),
    icon: LucideIcons.gitCommitHorizontal,
    place: place,
    view: Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const EdgeInsets.all(AleraTokens.space8),
          child: ManagementPlaceLine(
            icon: LucideIcons.gitCommitHorizontal,
            text: place,
          ),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        Expanded(
          child: CommittedChangesPane(
            runtimeId: runtimeId,
            workspaceId: review.workspaceId,
            document: document,
            onOpen: (_) {},
            readOnly: true,
          ),
        ),
      ],
    ),
  );
}

/// The changes that are not committed. Staging them is left to the worktree.
class const _Uncommitted({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_Uncommitted> createState() => _UncommittedState();
}

class _UncommittedState extends ConsumerState<_Uncommitted> {
  final _collapsed = <String>{};
  (String, MobileGitDiffArea)? _shown;

  @override
  Widget build(BuildContext context) => documentContent(
    ref.watch(workspaceGitStatusProvider(widget.runtimeId, widget.workspaceId)),
    (status) {
      final changes = changedFiles(status.items);
      if (changes.isEmpty) {
        return const Center(
          child: ManagementText('There are no uncommitted changes.'),
        );
      }
      final shown = changes.firstWhere(
        (change) => (change.$1.relativePath, change.$2) == _shown,
        orElse: () => changes.first,
      );
      final document = WorkbenchDocument(
        path: shown.$1.relativePath,
        area: shown.$2,
      );
      final list = ChangeList(
        lines: changeLines(
          changes,
          byArea: true,
          asTree: false,
          collapsed: _collapsed,
        ),
        changes: changes,
        collapsed: _collapsed,
        onToggle: (key) =>
            setState(() => _collapsed.remove(key) ? null : _collapsed.add(key)),
        onOpen: (change) =>
            setState(() => _shown = (change.$1.relativePath, change.$2)),
        readOnly: true,
      );
      return FilesBesideChanges(
        files: status.truncated
            ? Column(
                crossAxisAlignment: .stretch,
                children: [
                  const Padding(
                    padding: EdgeInsets.all(AleraTokens.space8),
                    child: Tr('Only the first changed files are shown.'),
                  ),
                  Expanded(child: list),
                ],
              )
            : list,
        changes: ChangesPane(
          key: ValueKey(document),
          runtimeId: widget.runtimeId,
          workspaceId: widget.workspaceId,
          document: document,
          onOpen: (_) {},
          readOnly: true,
        ),
      );
    },
  );
}
