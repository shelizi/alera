import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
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
  String? _error;
  Widget? _notice;
  String _query = '';
  final Set<String> _selected = {};
  bool _selecting = false;
  String? _selectionToken;
  bool get _batchSupported =>
      widget.allowWrites && widget.client.supportsNestedGitStashBatchIgnore;
  bool get _current => mounted && !_retired && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (!mounted || _retired || widget.isCurrent()) return;
      setState(() {
        _retired = true;
        _catalog = null;
        _selected.clear();
        _selecting = false;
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
      setState(() {
        if (_selectionToken != null && _selectionToken != catalog.token) {
          if (_selected.isNotEmpty && !keepNotice) {
            _notice = const MobileText(
              'Stash catalog changed. Selection cleared; review again.',
            );
          }
          _selected.clear();
          _selecting = false;
        }
        _selectionToken = catalog.token;
        _catalog = catalog;
      });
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
            title: const MobileText('Save tracked stash'),
            content: TextField(
              key: const ValueKey('nested-stash-description'),
              autofocus: true,
              decoration: InputDecoration(
                labelText: mobileText(context, 'Description (optional)'),
                errorText: valid
                    ? null
                    : mobileText(context, 'Use at most 512 bytes.'),
              ),
              onChanged: (value) => setDialogState(() => text = value),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(dialogContext),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                key: const ValueKey('nested-stash-description-next'),
                onPressed: valid
                    ? () => Navigator.pop(dialogContext, text)
                    : null,
                child: const MobileText('Review'),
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
    MobileNestedGitStashAction.dropBatch => 'Drop selected stashes',
    MobileNestedGitStashAction.ignore => 'Ignore file',
  };
  String _detail(MobileNestedGitStashAction action) => switch (action) {
    MobileNestedGitStashAction.save => 'Save staged and unstaged tracked changes. Untracked files stay in the working tree.',
    MobileNestedGitStashAction.apply => 'Restore the reviewed stash including its staged changes. Keep the stash entry.',
    MobileNestedGitStashAction.pop => 'Restore the reviewed stash including its staged changes. Remove the entry only after a successful apply.',
    MobileNestedGitStashAction.drop => 'Permanently remove only this stash entry. Working files and the index are preserved.',
    MobileNestedGitStashAction.discard =>
      'Restore the selected working file from the index.',
    MobileNestedGitStashAction.dropBatch => 'Permanently remove only the selected stash entries, including selections hidden by the search filter. Working files and the Git index stay unchanged.',
    MobileNestedGitStashAction.ignore =>
      'Append a literal rule to this repository’s root .gitignore.',
  };

  Future<void> _mutate(
    MobileNestedGitStashCatalog catalog,
    MobileNestedGitStashAction action, {
    MobileNestedGitStashItem? item,
    List<MobileNestedGitStashItem> batch = const [],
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
        batch: batch,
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
          title: Text(
            mobileText(context, 'Review {action}', {
              'action': mobileText(context, _label(action)),
            }),
          ),
          scrollable: true,
          content: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('/${catalog.scope.gitRoot}'),
              Text(
                mobileText(context, 'Branch: {name}', {
                  'name': catalog.scope.branch,
                }),
              ),
              if (item != null) ...[
                Text(item.message),
                SelectableText(item.oid),
              ],
              if (batch.isNotEmpty) ...[
                Text(
                  mobileText(context, '{count} selected stashes', {
                    'count': selection.batch.length,
                  }),
                ),
                for (final row in selection.batch) ...[
                  const SizedBox(height: 8),
                  Text(row.message),
                  SelectableText(row.oid),
                ],
              ],
              if (message != null && message.isNotEmpty) Text(message),
              const SizedBox(height: 8),
              MobileText(_detail(action)),
              const SizedBox(height: 8),
              Text(
                mobileText(context, 'Reviewed paths ({count})', {
                  'count': review.paths.length,
                }),
              ),
              for (final path in review.paths) Text(path),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('nested-stash-confirm'),
              style:
                  action == MobileNestedGitStashAction.drop ||
                      action == MobileNestedGitStashAction.dropBatch
                  ? FilledButton.styleFrom(
                      backgroundColor: Theme.of(context).colorScheme.error,
                      foregroundColor: Theme.of(context).colorScheme.onError,
                    )
                  : null,
              onPressed: () => Navigator.pop(context, true),
              child: Text(
                action == MobileNestedGitStashAction.drop ||
                        action == MobileNestedGitStashAction.dropBatch
                    ? mobileText(context, 'Drop')
                    : mobileText(context, 'Confirm'),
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
      setState(() {
        _selected.clear();
        _selecting = false;
        _notice = action == MobileNestedGitStashAction.dropBatch
            ? MobileText(
                'Dropped {count} selected stashes.',
                values: {'count': selection.batch.length},
              )
            : Builder(
                builder: (context) => MobileText(
                  '{action} completed.',
                  values: {'action': mobileText(context, _label(action))},
                ),
              );
      });
    } on Object {
      if (_current) {
        setState(() {
          _catalog = null;
          _selected.clear();
          _selecting = false;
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
    final selectedRows =
        catalog?.items.where((row) => _selected.contains(row.oid)).toList() ??
        [];
    final batchAllowed =
        _batchSupported && catalog?.canMutate == true && _current && !_busy;
    final selectableVisible = rows
        .where((row) => row.trackedOnly && !_selected.contains(row.oid))
        .toList();
    return PopScope(
      canPop: !_applying,
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('Nested stashes'),
          actions: [
            if (_batchSupported)
              IconButton(
                key: const ValueKey('nested-stash-select-mode'),
                tooltip: _selecting
                    ? mobileText(context, 'Clear selection')
                    : mobileText(context, 'Select stashes'),
                icon: Icon(_selecting ? Icons.close : Icons.checklist),
                onPressed: batchAllowed
                    ? () => setState(() {
                        _selecting = !_selecting;
                        _selected.clear();
                      })
                    : null,
              ),
            IconButton(
              key: const ValueKey('nested-stash-refresh'),
              tooltip: mobileText(context, 'Refresh stashes'),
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
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          Text(
                            '/${catalog.scope.gitRoot}',
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                          Text(
                            mobileText(context, '{branch} · {count} stashes', {
                              'branch': catalog.scope.branch,
                              'count': catalog.items.length,
                            }),
                          ),
                          if (catalog.state.truncated)
                            const MobileText(
                              'List limited to 100. Use desktop for changes.',
                            ),
                          if (catalog.state.operationInProgress)
                            const MobileText(
                              'Resolve current Git operation on desktop.',
                            ),
                          if (catalog.state.trackedChanges && !_selecting)
                            const MobileText(
                              'Tracked changes present. Apply and Pop require a clean tracked working tree.',
                            ),
                          if (!_selecting)
                            FilledButton.icon(
                              key: const ValueKey('nested-stash-save'),
                              icon: const Icon(Icons.inventory_2_outlined),
                              label: const MobileText('Save tracked stash'),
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
                            decoration: InputDecoration(
                              prefixIcon: const Icon(Icons.search),
                              hintText: mobileText(
                                context,
                                'Search description or OID',
                              ),
                            ),
                            onChanged: (value) =>
                                setState(() => _query = value),
                          ),
                          if (_selecting) ...[
                            Row(
                              children: [
                                Expanded(
                                  child: Text(
                                    mobileText(
                                      context,
                                      '{count} / {limit} selected',
                                      {
                                        'count': _selected.length,
                                        'limit': maxNestedStashBatch,
                                      },
                                    ),
                                    key: const ValueKey(
                                      'nested-stash-selected-count',
                                    ),
                                  ),
                                ),
                                TextButton(
                                  key: const ValueKey(
                                    'nested-stash-select-visible',
                                  ),
                                  onPressed:
                                      batchAllowed &&
                                          selectableVisible.isNotEmpty &&
                                          _selected.length < maxNestedStashBatch
                                      ? () => setState(
                                          () => _selected.addAll(
                                            selectableVisible
                                                .take(
                                                  maxNestedStashBatch -
                                                      _selected.length,
                                                )
                                                .map((row) => row.oid),
                                          ),
                                        )
                                      : null,
                                  child: const MobileText('Select visible'),
                                ),
                              ],
                            ),
                            FilledButton.tonalIcon(
                              key: const ValueKey('nested-stash-drop-selected'),
                              onPressed: batchAllowed && selectedRows.isNotEmpty
                                  ? () => _mutate(
                                      catalog,
                                      MobileNestedGitStashAction.dropBatch,
                                      batch: selectedRows,
                                    )
                                  : null,
                              icon: const Icon(Icons.delete_outline),
                              label: const MobileText('Review selected drop'),
                            ),
                          ],
                        ],
                      ),
                    ),
                    if (_busy && !_interacting) const LinearProgressIndicator(),
                    if (_notice != null)
                      Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 12),
                        child: _notice!,
                      ),
                    Expanded(
                      child: rows.isEmpty
                          ? const Center(
                              child: MobileText('No matching stashes'),
                            )
                          : ListView.builder(
                              itemCount: rows.length,
                              itemBuilder: (context, index) {
                                final item = rows[index];
                                return ListTile(
                                  key: ValueKey('nested-stash-${item.oid}'),
                                  leading: _selecting
                                      ? Checkbox(
                                          key: ValueKey(
                                            'nested-stash-select-${item.oid}',
                                          ),
                                          value: _selected.contains(item.oid),
                                          onChanged:
                                              batchAllowed &&
                                                  item.trackedOnly &&
                                                  (_selected.contains(
                                                        item.oid,
                                                      ) ||
                                                      _selected.length <
                                                          maxNestedStashBatch)
                                              ? (value) => setState(() {
                                                  if (value == true) {
                                                    _selected.add(item.oid);
                                                  } else {
                                                    _selected.remove(item.oid);
                                                  }
                                                })
                                              : null,
                                        )
                                      : null,
                                  title: Text(
                                    item.message,
                                    maxLines: 2,
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                  subtitle: Text(
                                    item.trackedOnly
                                        ? item.oid.substring(0, 12)
                                        : mobileText(
                                            context,
                                            'Contains untracked files · use desktop',
                                          ),
                                  ),
                                  onTap: !_busy && item.trackedOnly
                                      ? () => _preview(catalog, item)
                                      : null,
                                  trailing: _selecting
                                      ? null
                                      : PopupMenuButton<
                                          MobileNestedGitStashAction
                                        >(
                                          key: ValueKey(
                                            'nested-stash-actions-${item.oid}',
                                          ),
                                          tooltip: mobileText(
                                            context,
                                            'Stash actions',
                                          ),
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
                                                child: MobileText(
                                                  _label(action),
                                                ),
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
