import 'dart:async';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';

class WorkspaceNestedGitRemoteTagScreen extends StatefulWidget {
  const WorkspaceNestedGitRemoteTagScreen({
    super.key,
    required this.anchor,
    required this.client,
    required this.isCurrent,
    this.allowWrites = true,
  });
  final MobileNestedGitHistoryPage anchor;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;
  final bool allowWrites;
  @override
  State<WorkspaceNestedGitRemoteTagScreen> createState() =>
      _WorkspaceNestedGitRemoteTagScreenState();
}

class _WorkspaceNestedGitRemoteTagScreenState
    extends State<WorkspaceNestedGitRemoteTagScreen> {
  Timer? _guard;
  List<String> _remotes = const [];
  String? _remote, _error, _notice;
  String _query = '';
  final _searchController = TextEditingController();
  MobileNestedRemoteTagCatalog? _catalog;
  bool _busy = false, _retired = false, _applying = false, _confirming = false;
  bool get _current => mounted && !_retired && widget.isCurrent();
  bool get _writable =>
      _current &&
      !_busy &&
      !_confirming &&
      widget.allowWrites &&
      _catalog?.canMutate == true;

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
        _confirming = false;
      });
      _guard?.cancel();
    });
    unawaited(_load(initial: true));
  }

  @override
  void dispose() {
    _guard?.cancel();
    _searchController.dispose();
    super.dispose();
  }

  Future<void> _load({
    bool initial = false,
    String? remote,
    String? notice,
  }) async {
    if (!_current || _busy || _confirming) return;
    setState(() {
      _busy = true;
      _catalog = null;
      _error = null;
      _notice = notice;
      if (remote != null) _remote = remote;
    });
    try {
      final original = widget.anchor.scope;
      final scope = initial
          ? original
          : await widget.client.loadNestedGitScope(
              original.workspaceId,
              original.gitRoot,
            );
      if (!_current) return;
      if (scope.workspaceId != original.workspaceId ||
          scope.gitRoot != original.gitRoot ||
          scope.branch != original.branch ||
          scope.localBranches?.headOid != original.localBranches?.headOid) {
        throw const FormatException('Nested remote tag HEAD changed.');
      }
      final anchor = initial
          ? widget.anchor
          : await widget.client.loadNestedGitHistory(scope);
      if (!_current) return;
      if (!identical(anchor.scope, scope) || anchor.offset != 0) {
        throw const FormatException('Remote tag history differs.');
      }
      final remotes = await widget.client.loadNestedGitRemoteStatus(anchor);
      if (!_current) return;
      if (!identical(remotes.anchor, anchor)) {
        throw const FormatException('Remote catalog differs.');
      }
      final names = remotes.remotes
          .where((name) => !name.contains('/') && validNestedGitTagName(name))
          .toList();
      final selected = names.contains(_remote)
          ? _remote
          : names.length == 1
          ? names.single
          : null;
      setState(() {
        _remotes = List.unmodifiable(names);
        _remote = selected;
      });
      if (selected == null) return;
      final catalog = await widget.client.loadNestedGitRemoteTags(
        anchor,
        selected,
      );
      if (!_current || selected != _remote) return;
      if (!identical(catalog.anchor, anchor) || catalog.remote != selected) {
        throw const FormatException('Remote tags differ.');
      }
      setState(() => _catalog = catalog);
    } on Object {
      if (_current) {
        setState(() {
          _catalog = null;
          _error = 'Cannot verify remote tags. Check Host credentials and refresh, or return to Source Control.';
        });
      }
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  String _label(MobileNestedRemoteTagAction action) => switch (action) {
    MobileNestedRemoteTagAction.fetchTags => 'Fetch missing tags',
    MobileNestedRemoteTagAction.fetchTag => 'Fetch tag',
    MobileNestedRemoteTagAction.pushTag => 'Push tag',
    MobileNestedRemoteTagAction.deleteRemoteTag => 'Delete remote tag',
  };

  Future<void> _mutate(MobileNestedRemoteTagSelection selection) async {
    if (!_writable || !identical(selection.catalog, _catalog)) return;
    setState(() {
      _busy = true;
      _error = null;
      _notice = null;
    });
    bool applied = false, attempted = false;
    try {
      final review = await widget.client.reviewNestedGitRemoteTag(selection);
      if (!_current || !identical(selection.catalog, _catalog)) return;
      if (!identical(review.selection, selection)) {
        throw const FormatException('Remote tag review differs.');
      }
      final deleting =
          selection.action == MobileNestedRemoteTagAction.deleteRemoteTag;
      final pushing = selection.action == MobileNestedRemoteTagAction.pushTag;
      if (!mounted) return;
      setState(() => _confirming = true);
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text('Confirm ${_label(selection.action)}?'),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('/${selection.catalog.anchor.scope.gitRoot}'),
              Text('Remote: ${selection.catalog.remote}'),
              const SizedBox(height: 8),
              Text(
                deleting
                    ? 'Delete only the reviewed remote tag. The local tag, if present, is retained.'
                    : pushing
                    ? 'Create the exact remote tag. Existing remote tags are never overwritten.'
                    : 'Fetch exact tag objects and create missing local tags only. Branches and existing tags are preserved.',
              ),
              Text('${selection.changes.length} tag changes'),
              for (final change in selection.changes) ...[
                const Divider(),
                Text(
                  change['name'] as String,
                  style: Theme.of(context).textTheme.titleSmall,
                ),
                SelectableText(
                  (change['newOid'] ?? change['oldOid']) as String,
                  style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
                ),
              ],
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('nested-remote-tag-confirm'),
              style: deleting
                  ? FilledButton.styleFrom(
                      backgroundColor: Theme.of(context).colorScheme.error,
                      foregroundColor: Theme.of(context).colorScheme.onError,
                    )
                  : null,
              onPressed: () => Navigator.pop(context, true),
              child: Text(deleting ? 'Delete remote tag' : 'Apply'),
            ),
          ],
        ),
      );
      if (!_current ||
          !identical(selection.catalog, _catalog) ||
          confirmed != true) {
        return;
      }
      attempted = true;
      setState(() {
        _applying = true;
        _confirming = false;
      });
      await widget.client.applyNestedGitRemoteTag(review);
      if (!_current) return;
      applied = true;
    } on Object {
      if (_current) {
        setState(() {
          _catalog = null;
          _error = attempted
              ? 'Remote tag result unconfirmed. Refresh before retrying; the remote may have changed.'
              : 'Remote tag review changed or is unavailable. Refresh before retrying.';
        });
      }
    } finally {
      if (_current) {
        setState(() {
          _busy = false;
          _confirming = false;
          _applying = false;
        });
      }
    }
    if (applied && _current) {
      await _load(notice: '${_label(selection.action)} completed.');
    }
  }

  void _select(
    MobileNestedRemoteTagCatalog catalog,
    MobileNestedRemoteTagAction action, [
    MobileNestedRemoteTagRow? row,
  ]) {
    final selection = MobileNestedRemoteTagSelection.select(
      catalog,
      action,
      row,
    );
    if (selection != null) unawaited(_mutate(selection));
  }

  Widget _row(
    MobileNestedRemoteTagCatalog catalog,
    MobileNestedRemoteTagRow row,
  ) {
    final local = row.local, remote = row.remote;
    final status = row.matches
        ? 'Same object'
        : local == null
        ? 'Remote only'
        : remote == null
        ? 'Local only'
        : 'Different objects (no overwrite)';
    return Card(
      key: ValueKey('nested-remote-tag-row-${row.name}'),
      child: Padding(
        padding: const EdgeInsets.all(8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(row.name, style: Theme.of(context).textTheme.titleMedium),
            Text(status),
            if (local != null)
              SelectableText(
                'Local: ${local.oid}',
                style: Theme.of(context).textTheme.bodySmall,
              ),
            if (remote != null)
              SelectableText(
                'Remote: ${remote.oid}',
                style: Theme.of(context).textTheme.bodySmall,
              ),
            Wrap(
              spacing: 8,
              children: [
                if (catalog.canFetch(row))
                  OutlinedButton(
                    key: ValueKey('nested-remote-tag-fetch-${row.name}'),
                    onPressed: _writable
                        ? () => _select(
                            catalog,
                            MobileNestedRemoteTagAction.fetchTag,
                            row,
                          )
                        : null,
                    child: const Text('Fetch'),
                  ),
                if (catalog.canPush(row))
                  OutlinedButton(
                    key: ValueKey('nested-remote-tag-push-${row.name}'),
                    onPressed: _writable
                        ? () => _select(
                            catalog,
                            MobileNestedRemoteTagAction.pushTag,
                            row,
                          )
                        : null,
                    child: const Text('Push'),
                  ),
                if (catalog.canDelete(row))
                  TextButton(
                    key: ValueKey('nested-remote-tag-delete-${row.name}'),
                    style: TextButton.styleFrom(
                      foregroundColor: Theme.of(context).colorScheme.error,
                    ),
                    onPressed: _writable
                        ? () => _select(
                            catalog,
                            MobileNestedRemoteTagAction.deleteRemoteTag,
                            row,
                          )
                        : null,
                    child: const Text('Delete remote'),
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final catalog = _catalog;
    final query = _query.trim().toLowerCase();
    final rows =
        catalog?.rows
            .where(
              (row) =>
                  row.name.toLowerCase().contains(query) ||
                  (row.local?.oid.contains(query) ?? false) ||
                  (row.remote?.oid.contains(query) ?? false),
            )
            .toList() ??
        [];
    return PopScope(
      canPop: !_applying,
      child: Scaffold(
        appBar: AppBar(
          title: const Text('Remote tags'),
          actions: [
            IconButton(
              key: const ValueKey('nested-remote-tag-refresh'),
              tooltip: 'Refresh remote tags',
              onPressed: _current && !_busy && !_confirming ? _load : null,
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
              : Column(
                  children: [
                    if (_busy && !_confirming) const LinearProgressIndicator(),
                    Expanded(
                      child: ListView.builder(
                        padding: const EdgeInsets.all(12),
                        itemCount: rows.length + 1,
                        itemBuilder: (context, index) {
                          if (index > 0) return _row(catalog!, rows[index - 1]);
                          return Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              Text('/${widget.anchor.scope.gitRoot}'),
                              DropdownButton<String>(
                                key: const ValueKey('nested-remote-tag-remote'),
                                isExpanded: true,
                                value: _remote,
                                hint: const Text('Select configured remote'),
                                items: _remotes
                                    .map(
                                      (remote) => DropdownMenuItem(
                                        value: remote,
                                        child: Text(remote),
                                      ),
                                    )
                                    .toList(),
                                onChanged: !_busy && !_confirming
                                    ? (remote) {
                                        if (remote != null &&
                                            remote != _remote) {
                                          unawaited(_load(remote: remote));
                                        }
                                      }
                                    : null,
                              ),
                              if (_notice != null) Text(_notice!),
                              if (_error != null) Text(_error!),
                              if (_remotes.isEmpty && !_busy && _error == null)
                                const Text('No supported configured remotes.'),
                              if (catalog != null) ...[
                                Text(
                                  '${catalog.rows.length} local or remote tags',
                                ),
                                if (!catalog.canMutate || !widget.allowWrites)
                                  const Text(
                                    'Tag writes unavailable in this Git state.',
                                  ),
                                FilledButton.icon(
                                  key: const ValueKey(
                                    'nested-remote-tag-fetch-all',
                                  ),
                                  onPressed:
                                      _writable && catalog.fetchable.isNotEmpty
                                      ? () => _select(
                                          catalog,
                                          MobileNestedRemoteTagAction.fetchTags,
                                        )
                                      : null,
                                  icon: const Icon(Icons.download_outlined),
                                  label: Text(
                                    'Fetch missing tags (${catalog.fetchable.length})',
                                  ),
                                ),
                                const Text(
                                  'Different objects with the same tag name are never overwritten.',
                                ),
                                TextField(
                                  key: const ValueKey(
                                    'nested-remote-tag-search',
                                  ),
                                  controller: _searchController,
                                  enabled: !_busy,
                                  decoration: const InputDecoration(
                                    prefixIcon: Icon(Icons.search),
                                    hintText: 'Search tag or OID',
                                  ),
                                  onChanged: (value) =>
                                      setState(() => _query = value),
                                ),
                                if (rows.isEmpty)
                                  const Padding(
                                    padding: EdgeInsets.all(12),
                                    child: Text('No matching tags'),
                                  ),
                              ],
                            ],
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
