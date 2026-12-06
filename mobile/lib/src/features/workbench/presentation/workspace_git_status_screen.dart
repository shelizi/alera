import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_branch_switch.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_diff_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_commit_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_sync_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_stash_screen.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Mobile source control supports guarded staging, reviewed staged commits,
/// branch switching and read-only history.
class const WorkspaceGitStatusScreen({
  super.key,
  required final String hostId,
  required final String workspaceId,
  required final String workspaceName,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceGitStatusScreen> createState() =>
      _WorkspaceGitStatusScreenState();
}

class _WorkspaceGitStatusScreenState
    extends ConsumerState<WorkspaceGitStatusScreen> {
  static final Logger _logger = Logger('WorkspaceGitStatusScreen');
  late Future<MobileWorkspaceGitStatus> _status;
  bool _mutating = false;

  @override
  void initState() {
    super.initState();
    _status = _startStatusRead();
  }

  Future<MobileWorkspaceGitStatus> _startStatusRead() {
    final future = _fetchStatus();
    future.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    return future;
  }

  Future<MobileWorkspaceGitStatus> _fetchStatus() async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      return await client.loadWorkspaceGitStatus(widget.workspaceId);
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not load mobile Git status', error, stackTrace);
      rethrow;
    }
  }

  Future<void> _refresh() async {
    final next = _startStatusRead();
    setState(() {
      _status = next;
    });
    try {
      await next;
    } on Object {
      // FutureBuilder presents the status-read error, not a mutation failure.
    }
  }

  Future<void> _discard(MobileWorkspaceGitStatusEntry item) async {
    if (_mutating || !item.unstaged || item.status != 'modified') return;
    setState(() => _mutating = true);
    var attempted = false;
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      final review = await client.reviewWorkspaceGitDiscard(
        widget.workspaceId,
        item.relativePath,
      );
      if (!mounted) return;
      final approved = await showDialog<bool>(
        context: context,
        builder: (_) => AleraConfirmDialog(
          title: 'Discard unstaged changes?',
          message:
              'Permanently discard the current unstaged edits to ${item.relativePath}? The staged version will be restored and the index will stay unchanged.',
          confirmLabel: 'Discard',
        ),
      );
      if (!mounted || approved != true) return;
      attempted = true;
      await client.discardWorkspaceGitChanges(review);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: Text('Unstaged changes discarded')),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning(
        'Git discard not confirmed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              attempted
                  ? 'Discard not confirmed. Review Git status before retrying.'
                  : 'Cannot review this file for discard. Refresh or use desktop Git.',
            ),
          ),
        );
      }
    } finally {
      if (mounted) {
        try {
          await _refresh();
        } on Object {
          /* FutureBuilder displays the error. */
        }
        if (mounted) setState(() => _mutating = false);
      }
    }
  }

  Future<void> _openFile(
    MobileWorkspaceGitStatusEntry item, {
    required bool stagedGroup,
    required bool scoped,
  }) async {
    final area = !scoped
        ? null
        : stagedGroup
        ? MobileGitDiffArea.staged
        : item.untracked
        ? MobileGitDiffArea.untracked
        : MobileGitDiffArea.unstaged;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => area == null && item.status == 'added'
            ? WorkspaceFileViewerScreen(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                relativePath: item.relativePath,
              )
            : WorkspaceFileDiffScreen(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                relativePath: item.relativePath,
                area: area,
              ),
      ),
    );
    if (mounted) await _refresh();
  }

  Future<void> _setStaged(
    MobileWorkspaceGitStatusEntry item,
    bool stage,
  ) async {
    if (_mutating || item.status == 'conflict' || item.status == 'renamed') {
      return;
    }
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(stage ? 'Stage file changes?' : 'Unstage file changes?'),
        content: Text(
          stage
              ? 'Stage the current host version of ${item.relativePath}? The file may have changed since the last refresh.'
              : 'Remove ${item.relativePath} from the Git staging area? Working files will not be changed.',
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(stage ? 'Stage' : 'Unstage'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted || _mutating) return;
    setState(() => _mutating = true);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      await client.stageWorkspaceFile(
        workspaceId: widget.workspaceId,
        relativePath: item.relativePath,
        stage: stage,
      );
      if (mounted) await _refresh();
    } on Object catch (error, trace) {
      _logger.warning('Git staging action failed', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Git staging failed: $error')));
      }
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _setBatch(
    List<MobileWorkspaceGitStatusEntry> items,
    bool stage,
  ) async {
    if (_mutating || items.isEmpty) return;
    final paths = items.map((item) => item.relativePath).toSet().toList();
    final approved = await showDialog<bool>(
      context: context,
      builder: (_) => AleraConfirmDialog(
        title: stage ? 'Stage visible changes?' : 'Unstage visible changes?',
        message: stage
            ? 'Stage the current Host versions of ${paths.length} selected visible files?'
            : 'Remove ${paths.length} selected visible files from the index? Working files remain unchanged.',
        confirmLabel: stage ? 'Stage' : 'Unstage',
      ),
    );
    if (!mounted || approved != true || _mutating) return;
    setState(() => _mutating = true);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      await client.stageWorkspaceFiles(
        workspaceId: widget.workspaceId,
        relativePaths: paths,
        stage: stage,
      );
    } on Object catch (error, trace) {
      _logger.warning(
        'Batch staging not confirmed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: Text(
              'Batch not confirmed. Review the refreshed Git status.',
            ),
          ),
        );
      }
    } finally {
      if (mounted) {
        try {
          await _refresh();
        } on Object {
          /* FutureBuilder displays the error. */
        }
        if (mounted) setState(() => _mutating = false);
      }
    }
  }

  Future<void> _openStash() async {
    if (_mutating) return;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceGitStashScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
        ),
      ),
    );
    if (mounted) {
      try {
        await _refresh();
      } on Object {
        /* FutureBuilder displays the error. */
      }
    }
  }

  Future<void> _openSync() async {
    if (_mutating) return;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceGitSyncScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
        ),
      ),
    );
    if (mounted) {
      try {
        await _refresh();
      } on Object {
        /* FutureBuilder displays the error. */
      }
    }
  }

  Future<void> _openCommit() async {
    if (_mutating) return;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceGitCommitScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
        ),
      ),
    );
    if (mounted) {
      try {
        await _refresh();
      } on Object {
        /* FutureBuilder displays the error. */
      }
    }
  }

  Future<void> _switchBranch(WorkspaceSummary workspace) async {
    if (_mutating) return;
    setState(() => _mutating = true);
    try {
      final switched = await showSwitchWorkspaceBranch(
        context,
        ref,
        hostId: widget.hostId,
        workspace: workspace,
      );
      if (mounted && switched != null) await _refresh();
    } on Object catch (error, trace) {
      _logger.warning('Branch switch not confirmed', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('Branch switch not confirmed: $error')),
        );
        // A timeout may hide a successful checkout. Never retry automatically.
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
        try {
          await _refresh();
        } on Object {
          /* FutureBuilder displays the error. */
        }
      }
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final canDiffArea =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitDiffArea ==
        true;
    final canStage =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitStage ==
        true;
    final canBatch =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitBatch ==
        true;
    final canStash =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitStash ==
        true;
    final canSync =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitSync ==
        true;
    final canDiscard =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitDiscard ==
        true;
    final canCommit =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitCommit ==
        true;
    final canHistory =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitHistory ==
        true;
    final catalog = ref
        .watch(workspaceListControllerProvider(widget.hostId))
        .value;
    final workspace = catalog?.workspaceById(widget.workspaceId);
    final canSwitch =
        catalog?.supportsWorkspaceBranchSwitch == true &&
        workspace != null &&
        !workspace.isArchived &&
        workspace.branch != null &&
        catalog!.projects.any(
          (project) =>
              project.id == workspace.projectId &&
              project.supportsLinkedWorkspaces,
        );
    return Scaffold(
      appBar: AppBar(
        title: Text(
          'Source Control: ${widget.workspaceName}',
          overflow: TextOverflow.ellipsis,
        ),
        actions: <Widget>[
          if (canHistory)
            IconButton(
              tooltip: 'Commit History',
              icon: const Icon(Icons.history),
              onPressed: () => Navigator.of(context).push(
                MaterialPageRoute<void>(
                  builder: (_) => WorkspaceGitHistoryScreen(
                    hostId: widget.hostId,
                    workspaceId: widget.workspaceId,
                    workspaceName: widget.workspaceName,
                  ),
                ),
              ),
            ),
          IconButton(
            tooltip: 'Refresh Changes',
            onPressed: _mutating ? null : _refresh,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: FutureBuilder<MobileWorkspaceGitStatus>(
          future: _status,
          builder: (context, snapshot) {
            if (snapshot.connectionState != ConnectionState.done) {
              return const Center(child: CircularProgressIndicator());
            }
            if (snapshot.hasError) {
              return Center(
                child: Padding(
                  padding: AleraTokens.contentPadding,
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text('Cannot read Git status: ${snapshot.error}'),
                      TextButton.icon(
                        onPressed: _refresh,
                        icon: const Icon(Icons.refresh),
                        label: const Text('Retry'),
                      ),
                    ],
                  ),
                ),
              );
            }
            final status = snapshot.data;
            if (status == null) {
              return const Center(child: CircularProgressIndicator());
            }
            final staged = status.items.where((item) => item.staged).toList();
            final unstaged = status.items
                .where((item) => item.unstaged || !item.staged)
                .toList();
            bool eligible(MobileWorkspaceGitStatusEntry item) =>
                item.status != 'conflict' && item.status != 'renamed';
            final batchStage = unstaged
                .where((item) => item.unstaged && eligible(item))
                .toList();
            final batchUnstage = staged.where(eligible).toList();
            return RefreshIndicator(
              onRefresh: _refresh,
              child: ListView(
                key: PageStorageKey('git-status-${widget.workspaceId}'),
                physics: const AlwaysScrollableScrollPhysics(),
                children: <Widget>[
                  if (workspace?.branch != null)
                    ListTile(
                      leading: const Icon(Icons.account_tree_outlined),
                      title: Text(workspace!.branch!),
                      subtitle: const Text('Current branch'),
                      trailing: canSwitch
                          ? TextButton(
                              onPressed: _mutating
                                  ? null
                                  : () => _switchBranch(workspace),
                              child: const Text('Switch'),
                            )
                          : null,
                    ),
                  if (canSync || canStash)
                    Padding(
                      padding: AleraTokens.contentPadding,
                      child: Wrap(
                        spacing: 8,
                        runSpacing: 8,
                        children: [
                          if (canSync)
                            OutlinedButton.icon(
                              onPressed: _mutating ? null : _openSync,
                              icon: const Icon(Icons.sync),
                              label: const Text('Remote Sync'),
                            ),
                          if (canStash)
                            OutlinedButton.icon(
                              onPressed: _mutating ? null : _openStash,
                              icon: const Icon(Icons.inventory_2_outlined),
                              label: const Text('Git Stash'),
                            ),
                        ],
                      ),
                    ),
                  if (_mutating) const LinearProgressIndicator(),
                  if (canCommit)
                    Padding(
                      padding: AleraTokens.contentPadding,
                      child: FilledButton.icon(
                        onPressed:
                            _mutating ||
                                (!status.truncated &&
                                    !status.items.any((item) => item.staged))
                            ? null
                            : _openCommit,
                        icon: const Icon(Icons.check),
                        label: const Text('Review & Commit Staged'),
                      ),
                    ),
                  if (!canDiffArea && status.items.isNotEmpty)
                    const Padding(
                      padding: AleraTokens.contentPadding,
                      child: Text(
                        'This Host shows combined changes. Update it for separate staged and unstaged diffs.',
                      ),
                    ),
                  if (status.truncated)
                    const Padding(
                      padding: AleraTokens.contentPadding,
                      child: Text('Showing the first 200 changed files.'),
                    ),
                  if (status.items.isEmpty)
                    const ListTile(
                      leading: Icon(Icons.check_circle_outline),
                      title: Text('Working tree clean'),
                      subtitle: Text('No uncommitted changes.'),
                    ),
                  for (final group in [
                    (
                      title: 'Staged Changes',
                      items: staged,
                      batch: batchUnstage,
                      stage: false,
                    ),
                    (
                      title: 'Changes',
                      items: unstaged,
                      batch: batchStage,
                      stage: true,
                    ),
                  ]) ...[
                    if (group.items.isNotEmpty)
                      ListTile(
                        title: Text(
                          '${group.title} (${group.items.length})',
                          style: Theme.of(context).textTheme.titleSmall,
                        ),
                        trailing: canBatch
                            ? TextButton(
                                onPressed: _mutating || group.batch.isEmpty
                                    ? null
                                    : () => _setBatch(group.batch, group.stage),
                                child: Text(
                                  group.stage
                                      ? 'Stage visible'
                                      : 'Unstage visible',
                                ),
                              )
                            : null,
                      ),
                    for (final item in group.items)
                      ListTile(
                        key: ValueKey((
                          group.stage ? 'changes' : 'staged',
                          item.relativePath,
                        )),
                        leading: Icon(_statusIcon(item.status)),
                        title: Text(
                          item.relativePath,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        subtitle: Text(
                          '${_statusLabel(item.status)} · ${group.stage ? (item.untracked
                                    ? 'untracked'
                                    : item.unstaged
                                    ? 'unstaged'
                                    : 'changes') : 'staged'}',
                        ),
                        trailing: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            if (canStage &&
                                eligible(item) &&
                                (group.stage ? item.unstaged : item.staged))
                              IconButton(
                                key: ValueKey((
                                  group.stage ? 'stage' : 'unstage',
                                  item.relativePath,
                                )),
                                tooltip: group.stage
                                    ? 'Stage ${item.relativePath}'
                                    : 'Unstage ${item.relativePath}',
                                icon: Icon(
                                  group.stage ? Icons.add : Icons.remove,
                                ),
                                onPressed: _mutating
                                    ? null
                                    : () => _setStaged(item, group.stage),
                              ),
                            if (canDiscard &&
                                group.stage &&
                                item.unstaged &&
                                item.status == 'modified')
                              PopupMenuButton<String>(
                                tooltip: 'Git staging actions',
                                enabled: !_mutating,
                                onSelected: (_) => _discard(item),
                                itemBuilder: (_) => const [
                                  PopupMenuItem(
                                    value: 'discard',
                                    child: Text('Discard unstaged changes'),
                                  ),
                                ],
                              ),
                          ],
                        ),
                        onTap: _mutating
                            ? null
                            : () => _openFile(
                                item,
                                stagedGroup: !group.stage,
                                scoped: canDiffArea,
                              ),
                      ),
                  ],
                ],
              ),
            );
          },
        ),
      ),
    );
  }
}

IconData _statusIcon(String status) => switch (status) {
  'added' => Icons.add_circle_outline,
  'deleted' => Icons.remove_circle_outline,
  'conflict' => Icons.warning_amber_outlined,
  'renamed' => Icons.drive_file_rename_outline,
  _ => Icons.edit_note,
};

String _statusLabel(String status) => switch (status) {
  'added' => 'Added or untracked',
  'deleted' => 'Deleted',
  'conflict' => 'Merge conflict',
  'renamed' => 'Renamed',
  _ => 'Modified',
};
