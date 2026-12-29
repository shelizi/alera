import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workspace_git_branch_compare_cache_provider.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_branch_compare_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_history_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_review_scope.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// A tab beside the chat that looks at a worktree. The open worktree stays.
ManagementOpenFile managementReviewTab(
  ManagementAgentClient client,
  ManagementReviewTarget target,
  ManagementReviewView view,
) {
  final id = 'review:${view.name}:${target.id}';
  return ManagementOpenFile(
    id: id,
    name: target.workspaceName.isEmpty ? 'Git' : target.workspaceName,
    icon: _icon(view),
    view: _ReviewPage(
      key: ValueKey(id),
      id: id,
      client: client,
      target: target,
      view: view,
    ),
  );
}

IconData _icon(ManagementReviewView view) => switch (view) {
  ManagementReviewView.changes => Icons.difference_outlined,
  ManagementReviewView.graph => Icons.account_tree_outlined,
};

class _ReviewPage extends ConsumerWidget {
  const _ReviewPage({
    super.key,
    required this.id,
    required this.client,
    required this.target,
    required this.view,
  });
  final String id;
  final ManagementAgentClient client;
  final ManagementReviewTarget target;
  final ManagementReviewView view;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    WorkspaceTabRecord record(
      ManagementReview review,
      String part,
      int refreshed, {
      WorkspaceTabKind kind = WorkspaceTabKind.gitDiff,
      required Map<String, Object?> payload,
    }) => WorkspaceTabRecord(
      id: '$id:$part:$refreshed',
      workspaceId: review.workspaceId,
      title: review.branch ?? review.workspaceName,
      kind: kind,
      createdAt: _never,
      updatedAt: _never,
      payload: payload,
    );
    Widget git(ManagementReview review, WorkspaceTabRecord tab) =>
        _GitView(key: ValueKey(tab.id), review: review, tab: tab);
    return ManagementReviewPage(
      client: client,
      target: target,
      view: view,
      branchChanges: (_, review, refreshed) => git(
        review,
        record(
          review,
          'branch',
          refreshed,
          payload: {
            workspaceTabGitDiffSourcePayloadKey:
                WorkspaceGitDiffSource.branchCompare.key,
            workspaceTabGitDiffScopePayloadKey: WorkspaceGitDiffScope.all.key,
            workspaceTabGitDiffCommitOidPayloadKey: review.head,
            workspaceTabGitDiffParentOidPayloadKey: review.mergeBase,
            workspaceTabGitBranchCompareBaseRefPayloadKey: review.baseName,
            workspaceTabGitBranchCompareHeadRefPayloadKey:
                review.branch ?? review.head,
          },
        ),
      ),
      uncommitted: (_, review, refreshed) => git(
        review,
        record(
          review,
          'uncommitted',
          refreshed,
          payload: {
            workspaceTabGitDiffSourcePayloadKey:
                WorkspaceGitDiffSource.workingTree.key,
            workspaceTabGitDiffScopePayloadKey: WorkspaceGitDiffScope.all.key,
          },
        ),
      ),
      graph: (_, review, refreshed) => git(
        review,
        record(
          review,
          'graph',
          refreshed,
          kind: WorkspaceTabKind.gitHistory,
          payload: const {workspaceTabGitHistoryAllBranchesPayloadKey: true},
        ),
      ),
      openWorktree: (review) => _open(ref, review),
    );
  }

  Future<bool> _open(WidgetRef ref, ManagementReview review) async {
    final state = ref.read(workbenchControllerProvider);
    final workspace = _workspaceOf(state.workspacesByProject, review);
    final project = state.projects
        .where((project) => project.id == workspace?.projectId)
        .firstOrNull;
    if (workspace == null || project == null) return false;
    await ref
        .read(workbenchControllerProvider.notifier)
        .selectWorkspace(project: project, workspace: workspace);
    ref.read(managementBotTabsProvider.notifier).showWorkspace();
    return true;
  }
}

final _never = DateTime.utc(2000);

/// The worktree that was looked at, not another one that took its place.
Workspace? _workspaceOf(
  Map<String, List<Workspace>> workspaces,
  ManagementReview review,
) => workspaces.values
    .expand((items) => items)
    .where(
      (workspace) =>
          workspace.id == review.workspaceId &&
          (review.workspaceInstanceId.isEmpty ||
              workspace.instanceId == review.workspaceInstanceId),
    )
    .firstOrNull;

/// One of the Git views of the Workbench, only to look at.
class _GitView extends ConsumerStatefulWidget {
  const _GitView({super.key, required this.review, required this.tab});
  final ManagementReview review;
  final WorkspaceTabRecord tab;

  @override
  ConsumerState<_GitView> createState() => _GitViewState();
}

class _GitViewState extends ConsumerState<_GitView> {
  late final ProviderContainer _container = ProviderScope.containerOf(
    context,
    listen: false,
  );

  @override
  void initState() {
    super.initState();
    _container;
  }

  @override
  void dispose() {
    // No tab of the Workbench keeps it, so nothing else would let it go.
    _container.invalidate(
      workspaceGitBranchCompareCacheProvider(
        widget.tab.workspaceId,
        widget.tab.id,
      ),
    );
    super.dispose();
  }

  void _openDiff(WorkspaceTabRecord tab) {
    final review = widget.review;
    ref
        .read(managementBotTabsProvider.notifier)
        .openFile(
          ManagementOpenFile(
            id: tab.id,
            name: tab.title,
            icon: Icons.commit,
            place: managementPlaceText(
              project: review.projectName,
              worktree: review.workspaceName,
              branch: review.branch,
            ),
            view: _CommitView(key: ValueKey(tab.id), review: review, tab: tab),
          ),
        );
  }

  @override
  Widget build(BuildContext context) {
    final workspace = _workspaceOf(
      ref.watch(
        workbenchControllerProvider.select(
          (state) => state.workspacesByProject,
        ),
      ),
      widget.review,
    );
    if (workspace == null) {
      return const Center(
        child: ManagementText('The worktree could not be read.'),
      );
    }
    final tab = widget.tab;
    return WorkspaceGitReviewScope(
      openDiff: _openDiff,
      unchanged: const ManagementText('There are no uncommitted changes.'),
      child: tab.kind == WorkspaceTabKind.gitHistory
          ? WorkspaceGitHistorySurface(workspace: workspace, tab: tab)
          : usesCommittedFileNavigator(tab)
          ? WorkspaceGitBranchCompareSurface(workspace: workspace, tab: tab)
          : WorkspaceGitDiffSurface(workspace: workspace, tab: tab),
    );
  }
}

/// A commit chosen in the Git Graph of a review.
class _CommitView extends StatelessWidget {
  const _CommitView({super.key, required this.review, required this.tab});
  final ManagementReview review;
  final WorkspaceTabRecord tab;

  @override
  Widget build(BuildContext context) => Material(
    color: Theme.of(context).colorScheme.surface,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
          child: ManagementPlaceLine(
            icon: Icons.commit,
            style: Theme.of(context).textTheme.titleSmall,
            text: managementPlaceText(
              project: review.projectName,
              worktree: review.workspaceName,
              branch: review.branch,
            ),
          ),
        ),
        const Divider(height: 1),
        Expanded(
          child: _GitView(review: review, tab: tab),
        ),
      ],
    ),
  );
}
