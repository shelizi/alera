import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_history_screen.dart';
import 'package:flutter/material.dart';

/// Local observations of the nested repository's remote-tracking refs.
class WorkspaceNestedGitRemoteScreen extends StatefulWidget {
  const WorkspaceNestedGitRemoteScreen({
    super.key,
    required this.scope,
    required this.client,
    required this.isCurrent,
    this.allowSync = true,
  });
  final MobileNestedGitScope scope;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;
  final bool allowSync;

  @override
  State<WorkspaceNestedGitRemoteScreen> createState() =>
      _WorkspaceNestedGitRemoteScreenState();
}

class _WorkspaceNestedGitRemoteScreenState
    extends State<WorkspaceNestedGitRemoteScreen> {
  MobileNestedGitRemoteCatalog? _catalog;
  bool _busy = false;
  bool _applying = false;
  bool _interacting = false;
  bool _retired = false;
  String? _error;
  Widget? _notice;
  String _query = '';
  String? _filter;
  Timer? _guard;

  bool get _current => mounted && !_retired && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (!mounted || _retired || widget.isCurrent()) return;
      setState(() {
        _retired = true;
        _catalog = null;
        _busy = false;
        _applying = false;
        _interacting = false;
      });
      _guard?.cancel();
    });
    unawaited(_load(refreshScope: false));
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  Future<void> _load({
    bool refreshScope = true,
    bool preserveNotice = false,
  }) async {
    if (!_current || _busy) return;
    setState(() {
      _busy = true;
      _catalog = null;
      _error = null;
      if (!preserveNotice) _notice = null;
    });
    try {
      final scope = refreshScope
          ? await widget.client.loadNestedGitScope(
              widget.scope.workspaceId,
              widget.scope.gitRoot,
            )
          : widget.scope;
      if (!_current) return;
      if (scope.workspaceId != widget.scope.workspaceId ||
          scope.gitRoot != widget.scope.gitRoot ||
          scope.localBranches?.headOid == null) {
        throw const FormatException('Unexpected nested repository scope.');
      }
      final anchor = await widget.client.loadNestedGitHistory(scope);
      if (!_current) return;
      if (!identical(anchor.scope, scope) || anchor.offset != 0) {
        throw const FormatException('Unexpected nested Git history anchor.');
      }
      final catalog = await widget.client.loadNestedGitRemoteStatus(anchor);
      if (!_current) return;
      if (!identical(catalog.anchor, anchor)) {
        throw const FormatException('Unexpected nested remote catalog.');
      }
      setState(() {
        _catalog = catalog;
        if (!catalog.remotes.contains(_filter)) _filter = null;
      });
    } on Object {
      if (_current) {
        setState(
          () => _error = 'Cannot verify nested remote state. Return to Source Control and refresh.',
        );
      }
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  Future<void> _compare(
    MobileNestedGitRemoteCatalog catalog,
    MobileNestedGitRemoteBranch branch,
  ) async {
    if (!_current || _busy || !identical(_catalog, catalog)) return;
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceNestedGitRevisionScreen(
          selection: MobileNestedGitRevisionSelection.remote(catalog, branch),
          client: widget.client,
          isCurrent: () => _current && identical(_catalog, catalog),
        ),
      ),
    );
    if (_current) await _load();
  }

  String _status(MobileNestedGitRemoteCatalog catalog) =>
      switch (catalog.upstreamState) {
        'tracking' => mobileText(context, 'Upstream: {name}', {
          'name': catalog.upstreamName,
        }),
        'missing' => mobileText(context, 'Upstream not fetched: {name}', {
          'name': catalog.upstreamName,
        }),
        'noUpstream' => mobileText(context, 'No upstream configured'),
        'detached' => mobileText(context, 'Detached HEAD'),
        _ => mobileText(context, 'Unsupported upstream mapping'),
      };

  bool get _syncSupported =>
      widget.allowSync && widget.client.supportsNestedGitSync;

  String _label(MobileNestedGitSyncAction action) => switch (action) {
    MobileNestedGitSyncAction.fetch => 'Fetch',
    MobileNestedGitSyncAction.pull => 'Pull (fast-forward)',
    MobileNestedGitSyncAction.push => 'Push',
    MobileNestedGitSyncAction.setUpstream => 'Set upstream',
    MobileNestedGitSyncAction.checkoutRemote => 'Checkout remote branch',
    MobileNestedGitSyncAction.publish => 'Publish new branch',
    MobileNestedGitSyncAction.deleteRemote => 'Delete merged remote branch',
  };

  String _description(MobileNestedGitSyncAction action) => switch (action) {
    MobileNestedGitSyncAction.fetch => 'Update this remote’s tracking branches only. No tags, pruning, or submodules.',
    MobileNestedGitSyncAction.pull => 'Fetch, then fast-forward only to the reviewed commit. If the upstream changes, review again.',
    MobileNestedGitSyncAction.push =>
      'Push the reviewed local HEAD to the configured upstream. No force push.',
    MobileNestedGitSyncAction.checkoutRemote => 'Create a new local branch at the reviewed commit, checkout and set its upstream. Existing branches and local changes are protected. No network operation.',
    MobileNestedGitSyncAction.publish => 'Publish this exact local commit only if the remote branch does not exist, then set its upstream. Never overwrite an existing branch.',
    MobileNestedGitSyncAction.deleteRemote => 'Permanently delete the reviewed remote branch only if it is unchanged, fully merged into the verified remote default branch, and not tracked by any local branch. Local branches are preserved.',
    MobileNestedGitSyncAction.setUpstream => 'Change only the local branch’s tracking configuration. No network operation.',
  };

  List<MobileNestedGitSyncSelection> _choices(
    MobileNestedGitRemoteCatalog catalog,
    MobileNestedGitSyncAction action,
  ) {
    final choices = <MobileNestedGitSyncSelection>[];
    if (action == MobileNestedGitSyncAction.fetch ||
        action == MobileNestedGitSyncAction.publish) {
      for (final remote in catalog.remotes) {
        final selection = MobileNestedGitSyncSelection.select(
          catalog,
          action,
          remote,
        );
        if (selection != null) choices.add(selection);
      }
    } else {
      for (final target in catalog.items) {
        final selection = MobileNestedGitSyncSelection.select(
          catalog,
          action,
          target.remote,
          target: target,
        );
        if (selection != null) choices.add(selection);
      }
    }
    return choices;
  }

  Future<MobileNestedGitSyncSelection?> _choose(
    MobileNestedGitSyncAction action,
    List<MobileNestedGitSyncSelection> choices,
  ) async {
    if (choices.length == 1) return choices.single;
    var query = '';
    return showDialog<MobileNestedGitSyncSelection>(
      context: context,
      builder: (dialogContext) => StatefulBuilder(
        builder: (context, setDialogState) {
          final filtered = choices
              .where(
                (item) => (item.remoteTarget ?? item.remote)
                    .toLowerCase()
                    .contains(query),
              )
              .toList();
          return AlertDialog(
            title: MobileText(_label(action)),
            content: SizedBox(
              width: 300,
              height: 300,
              child: Column(
                children: [
                  TextField(
                    key: const ValueKey('nested-sync-target-search'),
                    decoration: InputDecoration(
                      labelText: mobileText(context, 'Search targets'),
                    ),
                    onChanged: (value) => setDialogState(
                      () => query = value.trim().toLowerCase(),
                    ),
                  ),
                  Expanded(
                    child: ListView.builder(
                      itemCount: filtered.length,
                      itemBuilder: (_, index) {
                        final item = filtered[index];
                        final name = item.remoteTarget ?? item.remote;
                        return ListTile(
                          key: ValueKey('nested-sync-target-$name'),
                          title: Text(
                            name,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: item.target == null
                              ? null
                              : Text(item.target!.oid.substring(0, 12)),
                          onTap: () => Navigator.pop(dialogContext, item),
                        );
                      },
                    ),
                  ),
                ],
              ),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(dialogContext),
                child: const MobileText('Cancel'),
              ),
            ],
          );
        },
      ),
    );
  }

  Future<void> _runSync(
    MobileNestedGitRemoteCatalog catalog,
    MobileNestedGitSyncAction action,
  ) async {
    if (!_current ||
        _busy ||
        !_syncSupported ||
        !identical(_catalog, catalog)) {
      return;
    }
    final choices = _choices(catalog, action);
    if (choices.isEmpty) return;
    setState(() {
      _busy = true;
      _notice = null;
      _interacting = true;
    });
    bool completed = false;
    try {
      final selection = await _choose(action, choices);
      if (!_current || !identical(_catalog, catalog) || selection == null) {
        return;
      }
      setState(() => _interacting = false);
      final review = await widget.client.reviewNestedGitSync(selection);
      if (!_current || !identical(_catalog, catalog)) return;
      if (!identical(review.selection, selection)) {
        throw const FormatException('Unexpected synchronization review.');
      }
      if (!mounted) return;
      setState(() => _interacting = true);
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(
            mobileText(context, 'Review {action}', {
              'action': mobileText(context, _label(action)),
            }),
          ),
          scrollable: true,
          content: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('/${catalog.anchor.scope.gitRoot}'),
              Text(
                mobileText(context, 'Branch: {name}', {
                  'name': catalog.anchor.scope.branch,
                }),
              ),
              const SizedBox(height: 8),
              Text(
                mobileText(context, 'Remote: {name}', {
                  'name': selection.remote,
                }),
              ),
              if (selection.remoteTarget != null)
                Text(
                  mobileText(context, 'Target: {name}', {
                    'name': selection.remoteTarget,
                  }),
                ),
              if (action == MobileNestedGitSyncAction.checkoutRemote)
                Text(
                  mobileText(context, 'New local branch: {name}', {
                    'name': selection.resultBranch,
                  }),
                ),
              const SizedBox(height: 8),
              const MobileText('Local HEAD'),
              SelectableText(selection.head),
              if (selection.target != null) ...[
                const MobileText('Reviewed remote commit'),
                SelectableText(selection.target!.oid),
              ],
              const SizedBox(height: 8),
              MobileText(_description(action)),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('nested-sync-confirm'),
              onPressed: () => Navigator.pop(context, true),
              style: action == MobileNestedGitSyncAction.deleteRemote
                  ? FilledButton.styleFrom(
                      backgroundColor: Theme.of(context).colorScheme.error,
                      foregroundColor: Theme.of(context).colorScheme.onError,
                    )
                  : null,
              child: Text(
                action == MobileNestedGitSyncAction.deleteRemote
                    ? mobileText(context, 'Delete')
                    : mobileText(context, 'Confirm'),
              ),
            ),
          ],
        ),
      );
      if (!_current || !identical(_catalog, catalog) || confirmed != true) {
        return;
      }
      setState(() {
        _applying = true;
        _interacting = false;
      });
      final result = await widget.client.applyNestedGitSync(review);
      if (!_current) return;
      if (result != selection.resultHead) {
        throw const FormatException('Unexpected synchronization receipt.');
      }
      setState(
        () => _notice = Builder(
          builder: (context) => MobileText(
            '{action} completed.',
            values: {'action': mobileText(context, _label(action))},
          ),
        ),
      );
      completed = true;
    } on Object {
      if (_current) {
        if (_applying) {
          setState(() {
            _catalog = null;
            _error = 'Synchronization result not confirmed. Git state may have changed. Refresh before retrying.';
          });
        } else {
          setState(
            () => _notice = const MobileText(
              'Cannot review synchronization. Refresh repository state.',
            ),
          );
        }
      }
    } finally {
      if (_current) {
        setState(() {
          _busy = false;
          _applying = false;
          _interacting = false;
        });
      }
    }
    if (completed && _current) await _load(preserveNotice: true);
  }

  @override
  Widget build(BuildContext context) {
    final catalog = _catalog;
    final query = _query.trim().toLowerCase();
    final items =
        catalog?.items
            .where(
              (item) =>
                  (_filter == null || item.remote == _filter) &&
                  (item.name.toLowerCase().contains(query) ||
                      item.oid.contains(query)),
            )
            .toList() ??
        [];
    return PopScope(
      canPop: !_applying,
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('Remote branches'),
          actions: [
            if (_syncSupported && catalog != null)
              PopupMenuButton<MobileNestedGitSyncAction>(
                key: const ValueKey('nested-remote-sync-menu'),
                tooltip: mobileText(context, 'Synchronize nested repository'),
                icon: const Icon(Icons.sync),
                enabled: _current && !_busy,
                onSelected: (action) => _runSync(catalog, action),
                itemBuilder: (_) => [
                  for (final action in MobileNestedGitSyncAction.values)
                    if (!action.remoteBranchAction ||
                        widget.client.supportsNestedGitRemoteBranchActions)
                      PopupMenuItem(
                        key: ValueKey('nested-sync-${action.name}'),
                        value: action,
                        enabled: _choices(catalog, action).isNotEmpty,
                        child: MobileText(_label(action)),
                      ),
                ],
              ),
            IconButton(
              key: const ValueKey('nested-remote-refresh'),
              tooltip: mobileText(context, 'Refresh remote-tracking refs'),
              onPressed: _current && !_busy ? _load : null,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: !_current
              ? const Center(
                  child: MobileText(
                    'Repository scope changed. Return to Source Control.',
                  ),
                )
              : _error != null
              ? Center(
                  child: Padding(
                    padding: const EdgeInsets.all(16),
                    child: MobileText(_error!),
                  ),
                )
              : catalog == null
              ? const Center(child: CircularProgressIndicator())
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Padding(
                      padding: const EdgeInsets.fromLTRB(12, 8, 12, 4),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            '/${widget.scope.gitRoot}',
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                          Text(
                            mobileText(context, 'Local: {name}', {
                              'name': catalog.anchor.scope.branch ?? "HEAD",
                            }),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          Text(
                            _status(catalog),
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                          if (catalog.upstreamState == 'tracking')
                            Text(
                              mobileText(
                                context,
                                'Ahead {ahead} · Behind {behind}',
                                {
                                  'ahead': catalog.ahead,
                                  'behind': catalog.behind,
                                },
                              ),
                              key: const ValueKey('nested-remote-divergence'),
                              style: Theme.of(context).textTheme.titleSmall,
                            ),
                          Text(
                            _syncSupported
                                ? mobileText(
                                    context,
                                    'Cached tracking refs · Fetch to refresh',
                                  )
                                : mobileText(
                                    context,
                                    'Cached tracking refs · no network refresh',
                                  ),
                          ),
                          if (catalog.truncated)
                            const MobileText(
                              'First 512 supported branches only.',
                            ),
                          if (catalog.omitted > 0)
                            Text(
                              mobileText(
                                context,
                                '{count} unsupported refs omitted.',
                                {'count': catalog.omitted},
                              ),
                            ),
                          if (catalog.remotes.isNotEmpty)
                            DropdownButton<String?>(
                              key: const ValueKey('nested-remote-filter'),
                              hint: const MobileText('All remotes'),
                              value: _filter,
                              isExpanded: true,
                              items: [
                                const DropdownMenuItem<String?>(
                                  value: null,
                                  child: MobileText('All remotes'),
                                ),
                                for (final remote in catalog.remotes)
                                  DropdownMenuItem<String?>(
                                    value: remote,
                                    child: Text(
                                      remote,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                    ),
                                  ),
                              ],
                              onChanged: _busy
                                  ? null
                                  : (value) => setState(() => _filter = value),
                            ),
                          TextField(
                            key: const ValueKey('nested-remote-search'),
                            enabled: !_busy,
                            decoration: InputDecoration(
                              labelText: mobileText(
                                context,
                                'Search remote branches',
                              ),
                              prefixIcon: const Icon(Icons.search),
                            ),
                            onChanged: (value) =>
                                setState(() => _query = value),
                          ),
                        ],
                      ),
                    ),
                    if (_busy && !_interacting) const LinearProgressIndicator(),
                    if (_notice != null)
                      Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 12,
                          vertical: 4,
                        ),
                        child: _notice!,
                      ),
                    Expanded(
                      child: items.isEmpty
                          ? Center(
                              child: Padding(
                                padding: const EdgeInsets.all(16),
                                child: Text(
                                  catalog.remotes.isEmpty
                                      ? mobileText(
                                          context,
                                          'No configured remotes.',
                                        )
                                      : mobileText(
                                          context,
                                          'No matching remote-tracking branches.',
                                        ),
                                ),
                              ),
                            )
                          : ListView.builder(
                              itemCount: items.length,
                              itemBuilder: (_, index) {
                                final branch = items[index];
                                final upstream =
                                    branch.name == catalog.upstreamName;
                                return ListTile(
                                  key: ValueKey('nested-remote-${branch.name}'),
                                  leading: Icon(
                                    upstream
                                        ? Icons.link
                                        : Icons.cloud_outlined,
                                  ),
                                  title: Text(
                                    branch.name,
                                    maxLines: 2,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                  subtitle: Text(
                                    '${branch.oid.substring(0, 12)}${upstream ? ' · ${mobileText(context, 'Upstream')}' : ''}',
                                  ),
                                  trailing: const Icon(Icons.compare_arrows),
                                  onTap: _busy
                                      ? null
                                      : () => _compare(catalog, branch),
                                );
                              },
                            ),
                    ),
                  ],
                ),
        ),
      ),
    );
  }
}
