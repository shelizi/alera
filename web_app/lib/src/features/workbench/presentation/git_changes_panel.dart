import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_git_actions.dart';
import 'package:alera_web/src/features/workbench/domain/changed_files.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/branches_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_box.dart';
import 'package:alera_web/src/features/workbench/presentation/git_sync_bar.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Changed files of the selected workspace, and what can be done with them.
class const GitChangesPanel({
  super.key,
  required final String runtimeId,
  required final WorkspaceSummary workspace,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<GitChangesPanel> createState() => _GitChangesPanelState();
}

class _GitChangesPanelState extends ConsumerState<GitChangesPanel> {
  bool _busy = false;

  Future<void> _run(Future<void> Function(WorkspaceGitActions git) act) async {
    final client = ref.read(hostConnectionProvider(widget.runtimeId)).value;
    if (_busy || client == null) return;
    setState(() => _busy = true);
    try {
      await act(.new(client: client, workspaceId: widget.workspace.id));
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        refreshWorkspaceFiles(ref.invalidate);
      }
    }
  }

  void _stage(List<String> paths, {required bool stage}) =>
      unawaited(_run((git) => git.stage(paths, stage: stage)));

  Future<void> _discard(MobileWorkspaceGitStatusEntry item) async {
    final confirmed = await confirmAction(
      context,
      title: 'Discard Changes?',
      message:
          'Unstaged changes to ${item.relativePath} will be lost. '
          'This cannot be undone.',
      action: 'Discard',
    );
    if (confirmed && mounted) {
      await _run((git) => git.discard(item.relativePath));
    }
  }

  Future<void> _showBranches(MobileRuntimeClient client) => showDialog<void>(
    context: context,
    builder: (_) => BranchesDialog(
      actions: .new(client: client, workspaceId: widget.workspace.id),
      onChanged: () {
        if (!mounted) return;
        refreshWorkspaceFiles(ref.invalidate);
        ref.invalidate(hostCatalogProvider(widget.runtimeId));
      },
    ),
  );

  @override
  Widget build(BuildContext context) {
    final provider = workspaceGitStatusProvider(
      widget.runtimeId,
      widget.workspace.id,
    );
    final client = ref.watch(hostConnectionProvider(widget.runtimeId)).value;
    final status = ref.watch(provider);
    final files = status.value?.items ?? const [];
    final changes = changedFiles(files);
    final staged = [
      for (final file in files)
        if (file.staged) file.relativePath,
    ];
    final unstaged = [
      for (final file in files)
        if (file.unstaged || file.untracked || !file.staged) file.relativePath,
    ];
    final canStage =
        !_busy &&
        status.hasValue &&
        (client?.supportsWorkspaceGitStage ?? false);
    return Material(
      color: AleraTokens.surface,
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          if (client != null)
            GitSyncBar(
              runtimeId: widget.runtimeId,
              workspaceId: widget.workspace.id,
              enabled: !_busy,
              branch: widget.workspace.branch,
              onBranches:
                  client.supportsWorkspaceGitBranchManage &&
                      client.supportsWorkspaceBranchSwitch
                  ? () => unawaited(_showBranches(client))
                  : null,
              onSync: (state, action) =>
                  unawaited(_run((git) => git.sync(state, action))),
            ),
          if (client?.supportsWorkspaceGitCommit ?? false)
            CommitBox(
              runtimeId: widget.runtimeId,
              workspaceId: widget.workspace.id,
              busy: _busy,
              staged: staged.toSet(),
              run: _run,
            ),
          Padding(
            padding: const EdgeInsets.only(left: AleraTokens.space12),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    changes.length == 1
                        ? '1 change'
                        : '${changes.length} changes',
                  ),
                ),
                _action(
                  'Stage All',
                  LucideIcons.listPlus,
                  canStage && unstaged.isNotEmpty
                      ? () => _stage(unstaged, stage: true)
                      : null,
                ),
                _action(
                  'Unstage All',
                  LucideIcons.listMinus,
                  canStage && staged.isNotEmpty
                      ? () => _stage(staged, stage: false)
                      : null,
                ),
                _action(
                  'Refresh Changes',
                  LucideIcons.refreshCw,
                  () => refreshWorkspaceFiles(ref.invalidate),
                ),
              ],
            ),
          ),
          SizedBox(
            height: 1,
            child: _busy ? const LinearProgressIndicator() : const Divider(),
          ),
          Expanded(
            child: switch (status) {
              AsyncValue(isLoading: false, error: final error?) =>
                AleraEmptyState(message: '$error'),
              AsyncValue(hasValue: false) => const Center(
                child: CircularProgressIndicator(),
              ),
              _ when changes.isNotEmpty => ListView.builder(
                itemCount: changes.length,
                itemBuilder: (_, index) => _row(
                  changes[index],
                  canStage: canStage,
                  canDiscard:
                      canStage &&
                      (client?.supportsWorkspaceGitDiscard ?? false),
                ),
              ),
              _ => const AleraEmptyState(message: 'No changes.'),
            },
          ),
        ],
      ),
    );
  }

  Widget _row(
    (MobileWorkspaceGitStatusEntry, MobileGitDiffArea) change, {
    required bool canStage,
    required bool canDiscard,
  }) {
    final (item, area) = change;
    final path = item.relativePath;
    final isStaged = area == .staged;
    return ListTile(
      key: ValueKey((path, area)),
      dense: true,
      visualDensity: .compact,
      contentPadding: const EdgeInsets.only(left: AleraTokens.space12),
      title: Text(path, overflow: .ellipsis),
      subtitle: Text(
        area == .untracked ? area.label : '${area.label} - ${item.status}',
      ),
      trailing: Row(
        mainAxisSize: .min,
        children: [
          // Discarding an untracked file would delete its only copy.
          if (area == .unstaged)
            _action(
              'Discard Changes',
              LucideIcons.undo2,
              canDiscard ? () => unawaited(_discard(item)) : null,
            ),
          _action(
            isStaged ? 'Unstage' : 'Stage',
            isStaged ? LucideIcons.minus : LucideIcons.plus,
            canStage ? () => _stage([path], stage: !isStaged) : null,
          ),
        ],
      ),
      onTap: () => widget.onOpen(.new(path: path, area: area)),
    );
  }

  Widget _action(String tooltip, IconData icon, VoidCallback? onPressed) =>
      IconButton(
        tooltip: tooltip,
        visualDensity: .compact,
        onPressed: onPressed,
        icon: Icon(icon, size: AleraTokens.space16),
      );
}
