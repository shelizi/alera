import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branch_actions.dart';
import 'package:alera_web/src/features/workbench/application/workspace_merge.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Switches, creates, renames and deletes branches of one workspace. Closes
/// once the workspace is on another branch.
class const BranchesDialog({
  super.key,
  required final WorkspaceBranchActions actions,

  /// Called after every change, even a failed one.
  required final VoidCallback onChanged,
}) extends StatefulWidget {
  @override
  State<BranchesDialog> createState() => _BranchesDialogState();
}

enum _BranchAction { create, merge, rebase, rename, delete }

class _BranchesDialogState extends State<BranchesDialog> {
  static const _width = 480.0;
  static const _height = 420.0;

  late var _catalog = widget.actions.load();
  String _filter = '';
  bool _busy = false;
  String? _error;

  WorkspaceMerge get _merge => .new(
    client: widget.actions.client,
    workspaceId: widget.actions.workspaceId,
  );

  Future<void> _integrate(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch branch, {
    required bool rebase,
  }) async {
    final confirmed = await confirmAction(
      context,
      title: rebase
          ? 'Rebase ${catalog.branch} Onto ${branch.name}?'
          : 'Merge ${branch.name} Into ${catalog.branch}?',
      message: rebase
          ? 'The commits of ${catalog.branch} are written again on top of '
                '${branch.name}. Do not do this to commits others already use.'
          : 'This can create a merge commit on ${catalog.branch}.',
      action: rebase ? 'Rebase' : 'Merge',
    );
    if (!confirmed || !mounted) return;
    String? notice;
    final done = await _run(
      () async => notice = rebase
          ? await _merge.rebaseOnto(branch)
          : await _merge.merge(branch),
    );
    if (mounted && done && notice != null) setState(() => _error = notice);
  }

  /// Runs one change. True when it was made.
  Future<bool> _run(Future<void> Function() change) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    var done = false;
    try {
      await change();
      done = true;
    } on Object catch (error) {
      // A message at the bottom of the page would be dimmed by this dialog.
      if (mounted) setState(() => _error = errorText(error));
    }
    widget.onChanged();
    if (mounted) {
      final catalog = widget.actions.load();
      setState(() {
        _busy = false;
        _catalog = catalog;
      });
    }
    return done;
  }

  Future<void> _leave(Future<void> Function() change) async {
    if (await _run(change) && mounted) Navigator.of(context).pop();
  }

  Future<bool> _confirmSwitch(String branch) => confirmAction(
    context,
    title: 'Switch to $branch?',
    message:
        'The files of this workspace change.\nOpen terminals and running Agents '
        'continue with the files of the new branch.',
    action: 'Switch',
  );

  Future<void> _switch(MobileLocalBranch branch) async {
    if (!await _confirmSwitch(branch.name) || !mounted) return;
    await _leave(() => widget.actions.switchTo(branch.name));
  }

  Future<void> _checkOut(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch remote,
  ) async {
    if (!await _confirmSwitch(remote.name) || !mounted) return;
    await _leave(() => widget.actions.checkOut(catalog, remote));
  }

  Future<void> _create(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch source,
  ) async {
    final name = await askName(
      context,
      title: 'New Branch From ${source.name}',
      current: '',
      action: 'Create and Switch',
      invalid: (name) => invalidBranchName(catalog, name),
    );
    if (name == null || !mounted) return;
    await _leave(() => widget.actions.create(catalog, source, name));
  }

  Future<void> _change(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch branch,
    _BranchAction action,
  ) async {
    switch (action) {
      case .create:
        await _create(catalog, branch);
      case .merge || .rebase:
        await _integrate(catalog, branch, rebase: action == .rebase);
      case .rename:
        final name = await askName(
          context,
          title: 'Rename Branch',
          current: branch.name,
          invalid: (name) =>
              name == branch.name ? null : invalidBranchName(catalog, name),
        );
        if (name == null || !mounted) return;
        await _run(() => widget.actions.rename(catalog, branch, name));
      case .delete:
        final confirmed = await confirmAction(
          context,
          title: 'Delete ${branch.name}?',
          message:
              'Its commits are part of the current branch and are kept.\n'
              'A branch of the same name on a remote is not deleted.',
          action: 'Delete',
        );
        if (!confirmed || !mounted) return;
        await _run(() => widget.actions.delete(catalog, branch));
    }
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Branches'),
    content: SizedBox(
      width: _width,
      height: _height,
      child: FutureBuilder(
        future: _catalog,
        builder: (context, snapshot) => switch (snapshot) {
          AsyncSnapshot(error: final error?) => AleraEmptyState(
            message: errorText(error),
          ),
          AsyncSnapshot(data: final catalog?) => _branches(
            catalog,
            // The old list stays visible until the new one is here.
            enabled: !_busy && snapshot.connectionState == .done,
          ),
          _ => const Center(child: CircularProgressIndicator()),
        },
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text('Close'),
      ),
    ],
  );

  Widget _branches(MobileLocalBranchCatalog catalog, {required bool enabled}) {
    final filter = _filter.trim().toLowerCase();
    final [local, remote] = [
      for (final items in [catalog.items, catalog.remoteItems ?? const []])
        [
          for (final branch in items)
            if (branch.name.toLowerCase().contains(filter)) branch,
        ],
    ];
    final current = catalog.find(catalog.branch);
    final change = enabled && catalog.canMutate;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Row(
          spacing: AleraTokens.space8,
          children: [
            Expanded(
              child: TextField(
                autofocus: true,
                onChanged: (text) => setState(() => _filter = text),
                decoration: const InputDecoration(hintText: 'Search branches'),
              ),
            ),
            FilledButton(
              onPressed: change && current != null
                  ? () => unawaited(_create(catalog, current))
                  : null,
              child: const Text('New Branch'),
            ),
          ],
        ),
        const SizedBox(height: AleraTokens.space8),
        SizedBox(
          height: 1,
          child: enabled ? null : const LinearProgressIndicator(),
        ),
        if (_error case final error?)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: AleraTokens.space8),
            child: Text(
              error,
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
          ),
        if (catalog.operationInProgress)
          const Text('Finish the merge or rebase in this workspace first.'),
        if (catalog.truncated || catalog.remoteTruncated)
          const Text(
            'This repository has too many branches to list them all, so some '
            'actions are off.',
          ),
        Expanded(
          child: local.isEmpty && remote.isEmpty
              ? const AleraEmptyState(message: 'No matching branches.')
              : ListView.builder(
                  itemCount: local.length + remote.length,
                  itemBuilder: (_, index) => index < local.length
                      ? _local(catalog, local[index], enabled, change)
                      : _remote(catalog, remote[index - local.length], change),
                ),
        ),
      ],
    );
  }

  Widget _local(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch branch,
    bool enabled,
    bool change,
  ) {
    final isCurrent = branch.name == catalog.branch;
    final elsewhere = !isCurrent && branch.workspaceId != null;
    return ListTile(
      key: ValueKey((branch.name, false)),
      dense: true,
      contentPadding: EdgeInsets.zero,
      enabled: enabled && !elsewhere,
      leading: Icon(
        isCurrent ? LucideIcons.check : LucideIcons.gitBranch,
        size: AleraTokens.space16,
      ),
      title: Text(branch.name, overflow: .ellipsis),
      subtitle: elsewhere
          ? Text('Open in ${branch.workspaceName}', overflow: .ellipsis)
          : branch.upstream == null
          ? null
          : Text(branch.upstream!, overflow: .ellipsis),
      trailing: PopupMenuButton<_BranchAction>(
        tooltip: 'Branch Actions',
        enabled: change,
        icon: const Icon(LucideIcons.ellipsis, size: AleraTokens.space16),
        onSelected: (action) => unawaited(_change(catalog, branch, action)),
        itemBuilder: (_) => [
          const PopupMenuItem(
            value: .create,
            child: Text('New Branch From Here'),
          ),
          if (widget.actions.client.supportsWorkspaceGitIntegrate)
            for (final (action, label) in [
              (_BranchAction.merge, 'Merge Into Current Branch'),
              (_BranchAction.rebase, 'Rebase Current Branch Onto This'),
            ])
              PopupMenuItem(
                value: action,
                enabled: !isCurrent,
                child: Text(label),
              ),
          PopupMenuItem(
            value: .rename,
            enabled: !isCurrent && !branch.protected,
            child: const Text('Rename'),
          ),
          PopupMenuItem(
            value: .delete,
            enabled: catalog.permits(.delete, branch),
            child: Text(
              isCurrent || branch.protected || branch.merged
                  ? 'Delete'
                  : 'Delete (Not Merged)',
            ),
          ),
        ],
      ),
      onTap: isCurrent || elsewhere ? null : () => unawaited(_switch(branch)),
    );
  }

  Widget _remote(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch branch,
    bool change,
  ) {
    final name = branch.name.substring(branch.name.indexOf('/') + 1);
    final exists = catalog.find(name) != null;
    return ListTile(
      key: ValueKey((branch.name, true)),
      dense: true,
      contentPadding: EdgeInsets.zero,
      enabled: change && !exists,
      leading: const Icon(LucideIcons.cloud, size: AleraTokens.space16),
      title: Text(branch.name, overflow: .ellipsis),
      subtitle: Text(exists ? 'Already a local branch' : 'Remote branch'),
      onTap: () => unawaited(_checkOut(catalog, branch)),
    );
  }
}
