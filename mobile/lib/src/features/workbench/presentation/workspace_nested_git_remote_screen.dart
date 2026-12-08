import 'dart:async';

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
  });
  final MobileNestedGitScope scope;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;

  @override
  State<WorkspaceNestedGitRemoteScreen> createState() =>
      _WorkspaceNestedGitRemoteScreenState();
}

class _WorkspaceNestedGitRemoteScreenState
    extends State<WorkspaceNestedGitRemoteScreen> {
  MobileNestedGitRemoteCatalog? _catalog;
  MobileNestedGitHistoryPage? _anchor;
  bool _busy = false;
  bool _retired = false;
  String? _error;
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
        _anchor = null;
        _busy = false;
      });
      _guard?.cancel();
    });
    unawaited(_load());
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    if (!_current || _busy) return;
    setState(() {
      _busy = true;
      _catalog = null;
      _error = null;
    });
    try {
      final anchor =
          _anchor ?? await widget.client.loadNestedGitHistory(widget.scope);
      if (!_current) return;
      if (!identical(anchor.scope, widget.scope) || anchor.offset != 0) {
        throw const FormatException('Unexpected nested Git history anchor.');
      }
      final catalog = await widget.client.loadNestedGitRemoteStatus(anchor);
      if (!_current) return;
      if (!identical(catalog.anchor, anchor)) {
        throw const FormatException('Unexpected nested remote catalog.');
      }
      setState(() {
        _anchor = anchor;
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
        'tracking' => 'Upstream: ${catalog.upstreamName}',
        'missing' => 'Upstream not fetched: ${catalog.upstreamName}',
        'noUpstream' => 'No upstream configured',
        'detached' => 'Detached HEAD',
        _ => 'Unsupported upstream mapping',
      };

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
    return Scaffold(
      appBar: AppBar(
        title: const Text('Remote branches'),
        actions: [
          IconButton(
            key: const ValueKey('nested-remote-refresh'),
            tooltip: 'Refresh remote-tracking refs',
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
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          '/${widget.scope.gitRoot}',
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        Text(
                          'Local: ${widget.scope.branch ?? 'HEAD'}',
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
                            'Ahead ${catalog.ahead} · Behind ${catalog.behind}',
                            key: const ValueKey('nested-remote-divergence'),
                            style: Theme.of(context).textTheme.titleSmall,
                          ),
                        const Text('Cached tracking refs · no network refresh'),
                        if (catalog.truncated)
                          const Text('First 512 supported branches only.'),
                        if (catalog.omitted > 0)
                          Text('${catalog.omitted} unsupported refs omitted.'),
                        if (catalog.remotes.isNotEmpty)
                          DropdownButton<String?>(
                            key: const ValueKey('nested-remote-filter'),
                            hint: const Text('All remotes'),
                            value: _filter,
                            isExpanded: true,
                            items: [
                              const DropdownMenuItem<String?>(
                                value: null,
                                child: Text('All remotes'),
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
                            onChanged: (value) =>
                                setState(() => _filter = value),
                          ),
                        TextField(
                          key: const ValueKey('nested-remote-search'),
                          decoration: const InputDecoration(
                            labelText: 'Search remote branches',
                            prefixIcon: Icon(Icons.search),
                          ),
                          onChanged: (value) => setState(() => _query = value),
                        ),
                      ],
                    ),
                  ),
                  Expanded(
                    child: items.isEmpty
                        ? Center(
                            child: Padding(
                              padding: const EdgeInsets.all(16),
                              child: Text(
                                catalog.remotes.isEmpty
                                    ? 'No configured remotes.'
                                    : 'No matching remote-tracking branches.',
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
                                  upstream ? Icons.link : Icons.cloud_outlined,
                                ),
                                title: Text(
                                  branch.name,
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                ),
                                subtitle: Text(
                                  '${branch.oid.substring(0, 12)}${upstream ? ' · Upstream' : ''}',
                                ),
                                trailing: const Icon(Icons.compare_arrows),
                                onTap: () => _compare(catalog, branch),
                              );
                            },
                          ),
                  ),
                ],
              ),
      ),
    );
  }
}
