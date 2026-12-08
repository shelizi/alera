import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_stash_preview_screen.dart';
import 'package:flutter/material.dart';

class WorkspaceNestedGitStashScreen extends StatefulWidget {
  const WorkspaceNestedGitStashScreen({
    super.key,
    required this.scope,
    required this.client,
    required this.isCurrent,
    this.allowWrites = true,
  });
  final MobileNestedGitScope scope;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;
  final bool allowWrites;
  @override
  State<WorkspaceNestedGitStashScreen> createState() =>
      _WorkspaceNestedGitStashScreenState();
}

class _WorkspaceNestedGitStashScreenState
    extends State<WorkspaceNestedGitStashScreen> {
  MobileNestedGitStashCatalog? _catalog;
  Timer? _guard;
  bool _retired = false, _busy = false, _interacting = false, _applying = false;
  String? _error, _notice;
  String _query = '';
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
    bool keepNotice = false,
  }) async {
    if (!_current || _busy) return;
    setState(() {
      _busy = true;
      _catalog = null;
      _error = null;
      if (!keepNotice) _notice = null;
    });
    try {
      final scope = refreshScope
          ? await widget.client.loadNestedGitScope(
              widget.scope.workspaceId,
              widget.scope.gitRoot,
            )
          : widget.scope;
      if (!_current) return;
      if (scope.gitRoot != widget.scope.gitRoot ||
          scope.workspaceId != widget.scope.workspaceId) {
        throw const FormatException('Unexpected nested scope.');
      }
      final catalog = await widget.client.loadNestedGitStashes(scope);
      if (!_current) return;
      if (!identical(catalog.scope, scope)) {
        throw const FormatException('Unexpected nested stash catalog.');
      }
      setState(() => _catalog = catalog);
    } on Object {
      if (_current) {
        setState(
          () => _error = 'Cannot verify nested stashes. Refresh or return to Source Control.',
        );
      }
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  Future<void> _preview(
    MobileNestedGitStashCatalog catalog,
    MobileNestedGitStashItem item,
  ) async {
    if (!_current ||
        _busy ||
        !identical(catalog, _catalog) ||
        !item.trackedOnly) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceGitStashPreviewScreen(
          workspaceId: catalog.scope.workspaceId,
          item: item.item,
          scopeLabel: '/${catalog.scope.gitRoot}',
          isCurrent: () => _current && identical(catalog, _catalog),
          load: () async {
            if (!_current || !identical(catalog, _catalog)) {
              throw StateError('Repository changed.');
            }
            final preview = await widget.client.loadNestedGitStashPreview(
              catalog,
              item,
            );
            if (!_current || !identical(catalog, _catalog)) {
              throw StateError('Repository changed.');
            }
            return preview;
          },
        ),
      ),
    );
    if (_current) await _load();
  }

  Future<String?> _description() async {
    var text = '';
    return showDialog<String>(
      context: context,
      builder: (dialogContext) => StatefulBuilder(
        builder: (context, setDialogState) {
          final valid =
              utf8.encode(text).length <= 512 &&
              !text.runes.any((r) => r < 32 || (r >= 127 && r <= 159));
          return AlertDialog(
            title: const Text('Save tracked stash'),
            content: TextField(
              key: const ValueKey('nested-stash-description'),
              autofocus: true,
              decoration: InputDecoration(
                labelText: 'Description (optional)',
                errorText: valid ? null : 'Use at most 512 bytes.',
              ),
              onChanged: (value) => setDialogState(() => text = value),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(dialogContext),
                child: const Text('Cancel'),
              ),
              FilledButton(
                key: const ValueKey('nested-stash-description-next'),
                onPressed: valid
                    ? () => Navigator.pop(dialogContext, text)
                    : null,
                child: const Text('Review'),
              ),
            ],
          );
        },
      ),
    );
  }

  String _label(MobileNestedGitStashAction action) => switch (action) {
    MobileNestedGitStashAction.save => 'Save stash',
    MobileNestedGitStashAction.apply => 'Apply stash',
    MobileNestedGitStashAction.pop => 'Pop stash',
    MobileNestedGitStashAction.drop => 'Drop stash',
    MobileNestedGitStashAction.discard => 'Discard',
  };
  String _detail(MobileNestedGitStashAction action) => switch (action) {
    MobileNestedGitStashAction.save => 'Save staged and unstaged tracked changes. Untracked files stay in the working tree.',
    MobileNestedGitStashAction.apply => 'Restore the reviewed stash including its staged changes. Keep the stash entry.',
    MobileNestedGitStashAction.pop => 'Restore the reviewed stash including its staged changes. Remove the entry only after a successful apply.',
    MobileNestedGitStashAction.drop => 'Permanently remove only this stash entry. Working files and the index are preserved.',
    MobileNestedGitStashAction.discard =>
      'Restore the selected working file from the index.',
  };

  Future<void> _mutate(
    MobileNestedGitStashCatalog catalog,
    MobileNestedGitStashAction action, {
    MobileNestedGitStashItem? item,
  }) async {
    if (!_current ||
        _busy ||
        !widget.allowWrites ||
        !identical(catalog, _catalog)) {
      return;
    }
    setState(() {
      _busy = true;
      _notice = null;
      _interacting = action == MobileNestedGitStashAction.save;
    });
    var success = false;
    try {
      final message = action == MobileNestedGitStashAction.save
          ? await _description()
          : null;
      if (!_current ||
          !identical(catalog, _catalog) ||
          (action == MobileNestedGitStashAction.save && message == null)) {
        return;
      }
      final selection = MobileNestedGitStashSelection.select(
        catalog,
        action,
        item: item,
        message: message,
      );
      if (selection == null) return;
      setState(() => _interacting = false);
      final review = await widget.client.reviewNestedGitStash(selection);
      if (!_current || !identical(catalog, _catalog)) return;
      if (!identical(review.selection, selection)) {
        throw const FormatException('Unexpected stash review.');
      }
      if (!mounted) return;
      setState(() => _interacting = true);
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text('Review ${_label(action)}'),
          scrollable: true,
          content: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('/${catalog.scope.gitRoot}'),
              Text('Branch: ${catalog.scope.branch}'),
              if (item != null) ...[
                Text(item.message),
                SelectableText(item.oid),
              ],
              if (message != null && message.isNotEmpty) Text(message),
              const SizedBox(height: 8),
              Text(_detail(action)),
              const SizedBox(height: 8),
              Text('Reviewed paths (${review.paths.length})'),
              for (final path in review.paths) Text(path),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('nested-stash-confirm'),
              style: action == MobileNestedGitStashAction.drop
                  ? FilledButton.styleFrom(
                      backgroundColor: Theme.of(context).colorScheme.error,
                      foregroundColor: Theme.of(context).colorScheme.onError,
                    )
                  : null,
              onPressed: () => Navigator.pop(context, true),
              child: Text(
                action == MobileNestedGitStashAction.drop ? 'Drop' : 'Confirm',
              ),
            ),
          ],
        ),
      );
      if (!_current || !identical(catalog, _catalog) || confirmed != true) {
        return;
      }
      setState(() {
        _applying = true;
        _interacting = false;
      });
      await widget.client.applyNestedGitStash(review);
      if (!_current) return;
      success = true;
      setState(() => _notice = '${_label(action)} completed.');
    } on Object {
      if (_current) {
        setState(() {
          _catalog = null;
          _error = _applying
              ? 'Stash result unconfirmed. Changes or conflicts may exist. Refresh before retrying; a failed apply does not automatically remove the stash.'
              : 'Cannot review stash operation. Refresh repository state.';
        });
      }
    } finally {
      if (_current) {
        setState(() {
          _busy = false;
          _interacting = false;
          _applying = false;
        });
      }
    }
    if (success && _current) await _load(keepNotice: true);
  }

  bool _eligible(
    MobileNestedGitStashCatalog catalog,
    MobileNestedGitStashAction action, {
    MobileNestedGitStashItem? item,
  }) =>
      _current &&
      !_busy &&
      widget.allowWrites &&
      MobileNestedGitStashSelection.select(
            catalog,
            action,
            item: item,
            message: action == MobileNestedGitStashAction.save ? '' : null,
          ) !=
          null;

  @override
  Widget build(BuildContext context) {
    final catalog = _catalog;
    final query = _query.trim().toLowerCase();
    final rows =
        catalog?.items
            .where(
              (row) =>
                  row.message.toLowerCase().contains(query) ||
                  row.oid.contains(query),
            )
            .toList() ??
        [];
    return PopScope(
      canPop: !_applying,
      child: Scaffold(
        appBar: AppBar(
          title: const Text('Nested stashes'),
          actions: [
            IconButton(
              key: const ValueKey('nested-stash-refresh'),
              tooltip: 'Refresh stashes',
              onPressed: _current && !_busy ? _load : null,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: !_current
              ? const Center(
                  child: Text(
                    'Repository scope changed. Return to Source Control.',
                  ),
                )
              : _error != null
              ? Center(
                  child: Padding(
                    padding: const EdgeInsets.all(16),
                    child: Text(_error!),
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
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          Text(
                            '/${catalog.scope.gitRoot}',
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                          Text(
                            '${catalog.scope.branch} · ${catalog.items.length} stashes',
                          ),
                          if (catalog.state.truncated)
                            const Text(
                              'List limited to 100. Use desktop for changes.',
                            ),
                          if (catalog.state.operationInProgress)
                            const Text(
                              'Resolve current Git operation on desktop.',
                            ),
                          if (catalog.state.trackedChanges)
                            const Text(
                              'Tracked changes present. Apply and Pop require a clean tracked working tree.',
                            ),
                          FilledButton.icon(
                            key: const ValueKey('nested-stash-save'),
                            icon: const Icon(Icons.inventory_2_outlined),
                            label: const Text('Save tracked stash'),
                            onPressed:
                                _eligible(
                                  catalog,
                                  MobileNestedGitStashAction.save,
                                )
                                ? () => _mutate(
                                    catalog,
                                    MobileNestedGitStashAction.save,
                                  )
                                : null,
                          ),
                          TextField(
                            key: const ValueKey('nested-stash-search'),
                            enabled: !_busy,
                            decoration: const InputDecoration(
                              prefixIcon: Icon(Icons.search),
                              hintText: 'Search description or OID',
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
                        padding: const EdgeInsets.symmetric(horizontal: 12),
                        child: Text(_notice!),
                      ),
                    Expanded(
                      child: rows.isEmpty
                          ? const Center(child: Text('No matching stashes'))
                          : ListView.builder(
                              itemCount: rows.length,
                              itemBuilder: (context, index) {
                                final item = rows[index];
                                return ListTile(
                                  key: ValueKey('nested-stash-${item.oid}'),
                                  title: Text(
                                    item.message,
                                    maxLines: 2,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                  subtitle: Text(
                                    item.trackedOnly
                                        ? item.oid.substring(0, 12)
                                        : 'Contains untracked files · use desktop',
                                  ),
                                  onTap: !_busy && item.trackedOnly
                                      ? () => _preview(catalog, item)
                                      : null,
                                  trailing:
                                      PopupMenuButton<
                                        MobileNestedGitStashAction
                                      >(
                                        key: ValueKey(
                                          'nested-stash-actions-${item.oid}',
                                        ),
                                        tooltip: 'Stash actions',
                                        enabled:
                                            !_busy &&
                                            widget.allowWrites &&
                                            item.trackedOnly,
                                        onSelected: (action) => _mutate(
                                          catalog,
                                          action,
                                          item: item,
                                        ),
                                        itemBuilder: (_) => [
                                          for (final action in [
                                            MobileNestedGitStashAction.apply,
                                            MobileNestedGitStashAction.pop,
                                            MobileNestedGitStashAction.drop,
                                          ])
                                            PopupMenuItem(
                                              key: ValueKey(
                                                'nested-stash-${action.name}-${item.oid}',
                                              ),
                                              value: action,
                                              enabled: _eligible(
                                                catalog,
                                                action,
                                                item: item,
                                              ),
                                              child: Text(_label(action)),
                                            ),
                                        ],
                                      ),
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
