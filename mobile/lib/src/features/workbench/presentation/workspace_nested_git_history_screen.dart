import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_file_screen.dart';
import 'package:flutter/material.dart';

const _retiredMessage = 'Repository scope changed. Return to Source Control.';
const _refreshMessage =
    'Nested Git history changed or is unavailable. Return to Source Control and refresh.';

/// History is an exact HEAD-anchored, read-only view, separate from root Git.
class WorkspaceNestedGitHistoryScreen extends StatefulWidget {
  const WorkspaceNestedGitHistoryScreen({
    super.key,
    required this.scope,
    required this.client,
    required this.isCurrent,
  });
  final MobileNestedGitScope scope;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;

  @override
  State<WorkspaceNestedGitHistoryScreen> createState() =>
      _WorkspaceNestedGitHistoryScreenState();
}

class _WorkspaceNestedGitHistoryScreenState
    extends State<WorkspaceNestedGitHistoryScreen> {
  final _pages = <MobileNestedGitHistoryPage>[];
  final _seen = <String>{};
  Timer? _guard;
  bool _retired = false;
  bool _busy = true;
  String? _error;
  String _query = '';

  bool get _current => mounted && !_retired && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (mounted && !_retired && !widget.isCurrent()) {
        setState(() {
          _retired = true;
          _busy = false;
          _pages.clear();
          _seen.clear();
        });
        _guard?.cancel();
      }
    });
    unawaited(_load(0));
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  Future<void> _load(int offset) async {
    final token = _pages.isEmpty ? null : _pages.first.scopeToken;
    try {
      final page = await widget.client.loadNestedGitHistory(
        widget.scope,
        offset: offset,
        scopeToken: token,
      );
      if (!_current) return;
      if (!identical(page.scope, widget.scope) ||
          page.offset != offset ||
          (token != null && token != page.scopeToken) ||
          page.items.any((item) => _seen.contains(item.oid))) {
        throw const FormatException('Unexpected nested history page.');
      }
      setState(() {
        _pages.add(page);
        _seen.addAll(page.items.map((item) => item.oid));
      });
    } on Object {
      if (_current) {
        setState(() {
          _error = _refreshMessage;
          _pages.clear();
          _seen.clear();
        });
      }
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  void _more() {
    if (!_current || _busy || _pages.isEmpty) return;
    final offset = _pages.last.nextOffset;
    if (offset == null) return;
    setState(() => _busy = true);
    unawaited(_load(offset));
  }

  Future<void> _openRevision(MobileNestedGitRevisionSelection selection) async {
    if (!_current || _busy || !_pages.contains(selection.page)) return;
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceNestedGitRevisionScreen(
          selection: selection,
          client: widget.client,
          isCurrent: () => _current && _pages.contains(selection.page),
        ),
      ),
    );
  }

  Future<void> _openFileHistory() async {
    if (!_current ||
        _busy ||
        _pages.isEmpty ||
        !widget.client.supportsNestedGitFileHistory) {
      return;
    }
    final anchor = _pages.first;
    var path = '';
    final chosen = await showDialog<String>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const MobileText('File history / blame'),
        content: TextField(
          key: const ValueKey('nested-file-history-path'),
          decoration: InputDecoration(
            labelText: mobileText(context, 'Repository-relative file path'),
            hintText: 'src/file.dart',
          ),
          autocorrect: false,
          enableSuggestions: false,
          onChanged: (value) => path = value,
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialogContext),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(dialogContext, path),
            child: const MobileText('Open file'),
          ),
        ],
      ),
    );
    if (!_current || chosen == null || !_pages.contains(anchor)) return;
    if (!validNestedGitPath(chosen)) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: MobileText('Enter a safe repository-relative file path.'),
        ),
      );
      return;
    }
    if (!mounted) return;
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceNestedGitFileScreen(
          anchor: anchor,
          path: chosen,
          client: widget.client,
          isCurrent: () => _current && _pages.contains(anchor),
        ),
      ),
    );
  }

  Future<void> _compare() async {
    if (!_current || _busy || _pages.isEmpty) return;
    final page = _pages.first;
    final branches = widget.scope.localBranches!.items
        .where((branch) => !branch.current)
        .toList(growable: false);
    if (branches.isEmpty) return;
    final selected = await showDialog<MobileNestedGitBranch>(
      context: context,
      builder: (context) => _BranchComparisonPicker(
        branches: branches,
        current: widget.scope.branch ?? mobileText(context, 'Detached HEAD'),
        truncated: widget.scope.localBranches!.truncated,
      ),
    );
    if (!_current || selected == null || !_pages.contains(page)) return;
    await _openRevision(
      MobileNestedGitRevisionSelection.branch(page, selected),
    );
  }

  @override
  Widget build(BuildContext context) {
    final query = _query.trim().toLowerCase();
    final entries = [
      for (final page in _pages)
        for (final commit in page.items)
          if (query.isEmpty ||
              commit.summary.toLowerCase().contains(query) ||
              commit.author.toLowerCase().contains(query) ||
              commit.oid.contains(query))
            (page, commit),
    ];
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Git history'),
        actions: [
          if (_pages.isNotEmpty && widget.client.supportsNestedGitFileHistory)
            IconButton(
              key: const ValueKey('nested-file-history-open'),
              tooltip: mobileText(context, 'File history / blame'),
              onPressed: _busy ? null : _openFileHistory,
              icon: const Icon(Icons.manage_search),
            ),
        ],
      ),
      body: SafeArea(
        child: !_current
            ? const Center(child: MobileText(_retiredMessage))
            : _error != null
            ? Center(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: MobileText(_error!),
                ),
              )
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
                          mobileText(context, 'History of {branch}', {
                            'branch':
                                widget.scope.branch ??
                                mobileText(context, "Detached HEAD"),
                          }),
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        TextField(
                          key: const ValueKey('nested-history-search'),
                          decoration: InputDecoration(
                            labelText: mobileText(
                              context,
                              'Search loaded commits',
                            ),
                            prefixIcon: const Icon(Icons.search),
                          ),
                          onChanged: (value) => setState(() => _query = value),
                        ),
                        if (_pages.isNotEmpty)
                          Text(
                            mobileText(context, '{count} commits loaded', {
                              'count': _seen.length,
                            }),
                            style: Theme.of(context).textTheme.bodySmall,
                          ),
                      ],
                    ),
                  ),
                  if (_pages.isNotEmpty &&
                      widget.scope.localBranches!.items.any(
                        (item) => !item.current,
                      ))
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 12),
                      child: OutlinedButton.icon(
                        key: const ValueKey('nested-history-compare'),
                        onPressed: _busy ? null : _compare,
                        icon: const Icon(Icons.compare_arrows),
                        label: const MobileText('Compare local branch'),
                      ),
                    ),
                  if (_busy) const LinearProgressIndicator(),
                  Expanded(
                    child: entries.isEmpty && !_busy
                        ? const Center(
                            child: MobileText('No matching loaded commits.'),
                          )
                        : ListView.builder(
                            itemCount: entries.length,
                            itemBuilder: (_, i) {
                              final (page, commit) = entries[i];
                              return ListTile(
                                key: ValueKey('nested-history-${commit.oid}'),
                                leading: const Icon(Icons.commit),
                                title: Text(
                                  commit.summary.isEmpty
                                      ? mobileText(
                                          context,
                                          '(No commit message)',
                                        )
                                      : commit.summary,
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                ),
                                subtitle: Text(
                                  '${commit.oid.substring(0, 12)} · ${commit.author}'
                                  '${commit.parentCount > 1 ? " · ${mobileText(context, 'Merge')}" : ""}',
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                ),
                                trailing: const Icon(Icons.chevron_right),
                                onTap: _busy
                                    ? null
                                    : () => _openRevision(
                                        MobileNestedGitRevisionSelection.commit(
                                          page,
                                          commit,
                                        ),
                                      ),
                              );
                            },
                          ),
                  ),
                  if (_pages.isNotEmpty && _pages.last.truncated)
                    const Padding(
                      padding: EdgeInsets.all(12),
                      child: MobileText('First 2,000 commits only.'),
                    ),
                  if (_pages.isNotEmpty && _pages.last.nextOffset != null)
                    Padding(
                      padding: const EdgeInsets.all(12),
                      child: OutlinedButton(
                        key: const ValueKey('nested-history-more'),
                        onPressed: _busy ? null : _more,
                        child: const MobileText('Load more commits'),
                      ),
                    ),
                ],
              ),
      ),
    );
  }
}

class _BranchComparisonPicker extends StatefulWidget {
  const _BranchComparisonPicker({
    required this.branches,
    required this.current,
    required this.truncated,
  });
  final List<MobileNestedGitBranch> branches;
  final String current;
  final bool truncated;
  @override
  State<_BranchComparisonPicker> createState() =>
      _BranchComparisonPickerState();
}

class _BranchComparisonPickerState extends State<_BranchComparisonPicker> {
  String _query = '';
  @override
  Widget build(BuildContext context) {
    final items = widget.branches
        .where((item) => item.name.toLowerCase().contains(_query.toLowerCase()))
        .toList(growable: false);
    return AlertDialog(
      title: const MobileText('Compare local branch'),
      content: SizedBox(
        width: 420,
        height: 300,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              mobileText(context, 'Base: {name} (HEAD)', {
                'name': widget.current,
              }),
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
            const MobileText('Select target branch'),
            if (widget.truncated)
              const MobileText('First 512 local branches only.'),
            TextField(
              key: const ValueKey('nested-compare-branch-search'),
              decoration: InputDecoration(
                labelText: mobileText(context, 'Search branches'),
              ),
              onChanged: (value) => setState(() => _query = value),
            ),
            Expanded(
              child: ListView.builder(
                itemCount: items.length,
                itemBuilder: (context, index) {
                  final branch = items[index];
                  return ListTile(
                    key: ValueKey('nested-compare-branch-${branch.name}'),
                    contentPadding: EdgeInsets.zero,
                    title: Text(
                      branch.name,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    subtitle: Text(branch.oid.substring(0, 12)),
                    onTap: () => Navigator.pop(context, branch),
                  );
                },
              ),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const MobileText('Cancel'),
        ),
      ],
    );
  }
}

class WorkspaceNestedGitRevisionScreen extends StatefulWidget {
  const WorkspaceNestedGitRevisionScreen({
    super.key,
    required this.selection,
    required this.client,
    required this.isCurrent,
  });
  final MobileNestedGitRevisionSelection selection;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;
  @override
  State<WorkspaceNestedGitRevisionScreen> createState() =>
      _NestedRevisionScreenState();
}

class _NestedRevisionScreenState
    extends State<WorkspaceNestedGitRevisionScreen> {
  Timer? _guard;
  bool _retired = false;
  bool _loading = true;
  String? _error;
  String _query = '';
  MobileNestedGitRevisionFiles? _files;
  bool get _current => mounted && !_retired && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (mounted && !_retired && !widget.isCurrent()) {
        setState(() {
          _retired = true;
          _files = null;
          _loading = false;
        });
        _guard?.cancel();
      }
    });
    unawaited(_load());
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final files = await widget.client.loadNestedGitRevision(widget.selection);
      if (!_current) return;
      if (!identical(files.selection, widget.selection)) {
        throw const FormatException('Unexpected nested revision.');
      }
      setState(() => _files = files);
    } on Object {
      if (_current) setState(() => _error = _refreshMessage);
    } finally {
      if (_current) setState(() => _loading = false);
    }
  }

  Future<void> _openPatch(
    MobileNestedGitRevisionFiles files,
    String path,
  ) async {
    if (!_current || !identical(_files, files)) return;
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => _NestedRevisionPatchScreen(
          files: files,
          path: path,
          client: widget.client,
          isCurrent: () => _current && identical(_files, files),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final sel = widget.selection;
    final files = _files;
    final items =
        files?.items
            .where(
              (item) => item.path.toLowerCase().contains(_query.toLowerCase()),
            )
            .toList() ??
        [];
    final compare =
        sel.kind == 'branch' || sel.kind == 'remote' || sel.kind == 'tag';
    final base =
        sel.baseCommit?.substring(0, 12) ?? mobileText(context, 'Empty tree');
    return Scaffold(
      appBar: AppBar(
        title: Text(
          sel.kind == 'remote'
              ? mobileText(context, 'Remote branch comparison')
              : compare
              ? mobileText(context, 'Branch comparison')
              : mobileText(context, 'Commit changes'),
        ),
      ),
      body: SafeArea(
        child: !_current
            ? const Center(child: MobileText(_retiredMessage))
            : _loading
            ? const Center(child: CircularProgressIndicator())
            : _error != null
            ? Center(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: MobileText(_error!),
                ),
              )
            : Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Padding(
                    padding: const EdgeInsets.all(12),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          '/${sel.page.scope.gitRoot}',
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        Text(
                          mobileText(context, 'Base: {name}', {
                            'name': compare
                                ? '${sel.page.scope.branch ?? "HEAD"} · $base'
                                : base,
                          }),
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        Text(
                          mobileText(context, 'Target: {name}', {
                            'name': compare
                                ? '${sel.targetBranch} · ${sel.targetCommit.substring(0, 12)}'
                                : sel.targetCommit.substring(0, 12),
                          }),
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        Text(
                          sel.kind == 'remote'
                              ? mobileText(
                                  context,
                                  'HEAD → remote-tracking branch',
                                )
                              : sel.kind == 'tag'
                              ? mobileText(context, 'HEAD → selected tag')
                              : compare
                              ? mobileText(context, 'HEAD → selected branch')
                              : mobileText(
                                  context,
                                  'Commit versus first parent (or empty tree)',
                                ),
                        ),
                        Text(
                          mobileText(context, '{count} changed files', {
                            'count': files?.items.length ?? 0,
                          }),
                        ),
                        if (files?.truncated == true)
                          const MobileText('First 200 eligible changes only.'),
                        if ((files?.omitted ?? 0) > 0)
                          Text(
                            mobileText(
                              context,
                              '{count} unsupported or protected paths omitted.',
                              {'count': files!.omitted},
                            ),
                          ),
                        TextField(
                          key: const ValueKey('nested-revision-search'),
                          decoration: InputDecoration(
                            labelText: mobileText(
                              context,
                              'Search changed files',
                            ),
                            prefixIcon: const Icon(Icons.search),
                          ),
                          onChanged: (value) => setState(() => _query = value),
                        ),
                      ],
                    ),
                  ),
                  Expanded(
                    child: items.isEmpty
                        ? const Center(
                            child: MobileText('No matching eligible changes.'),
                          )
                        : ListView.builder(
                            itemCount: items.length,
                            itemBuilder: (_, index) {
                              final file = items[index];
                              return ListTile(
                                key: ValueKey('nested-revision-${file.path}'),
                                leading: const Icon(Icons.difference_outlined),
                                title: Text(
                                  file.path,
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                ),
                                subtitle: MobileText(file.status),
                                trailing:
                                    widget.client.supportsNestedGitFileHistory
                                    ? IconButton(
                                        key: ValueKey(
                                          'nested-revision-file-history-${file.path}',
                                        ),
                                        tooltip: mobileText(
                                          context,
                                          'File history / blame',
                                        ),
                                        icon: const Icon(Icons.history),
                                        onPressed: () {
                                          if (!_current ||
                                              !identical(_files, files)) {
                                            return;
                                          }
                                          unawaited(
                                            Navigator.of(context).push<void>(
                                              MaterialPageRoute(
                                                builder: (_) =>
                                                    WorkspaceNestedGitFileScreen(
                                                      anchor: sel.page,
                                                      path: file.path,
                                                      client: widget.client,
                                                      isCurrent: () =>
                                                          _current &&
                                                          identical(
                                                            _files,
                                                            files,
                                                          ),
                                                    ),
                                              ),
                                            ),
                                          );
                                        },
                                      )
                                    : const Icon(Icons.chevron_right),
                                onTap: () => _openPatch(files!, file.path),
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

class _NestedRevisionPatchScreen extends StatefulWidget {
  const _NestedRevisionPatchScreen({
    required this.files,
    required this.path,
    required this.client,
    required this.isCurrent,
  });
  final MobileNestedGitRevisionFiles files;
  final String path;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;
  @override
  State<_NestedRevisionPatchScreen> createState() =>
      _NestedRevisionPatchScreenState();
}

class _NestedRevisionPatchScreenState
    extends State<_NestedRevisionPatchScreen> {
  Timer? _guard;
  bool _retired = false;
  bool _loading = true;
  String? _error;
  MobileNestedGitRevisionPatch? _patch;
  bool get _current => mounted && !_retired && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (mounted && !_retired && !widget.isCurrent()) {
        setState(() {
          _retired = true;
          _patch = null;
          _loading = false;
        });
        _guard?.cancel();
      }
    });
    unawaited(_load());
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final patch = await widget.client.loadNestedGitRevisionPatch(
        widget.files,
        widget.path,
      );
      if (_current) setState(() => _patch = patch);
    } on Object {
      if (_current) setState(() => _error = _refreshMessage);
    } finally {
      if (_current) setState(() => _loading = false);
    }
  }

  String _diffLabel(BuildContext context) =>
      switch (widget.files.selection.kind) {
        'branch' => mobileText(context, 'branch diff'),
        'remote' => mobileText(context, 'remote diff'),
        'tag' => mobileText(context, 'tag diff'),
        'commit' => mobileText(context, 'commit diff'),
        final kind => '$kind diff',
      };
  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text(widget.path, overflow: TextOverflow.ellipsis)),
    body: SafeArea(
      child: !_current
          ? const Center(child: MobileText(_retiredMessage))
          : _loading
          ? const Center(child: CircularProgressIndicator())
          : _error != null
          ? Center(
              child: Padding(
                padding: const EdgeInsets.all(16),
                child: MobileText(_error!),
              ),
            )
          : Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.all(12),
                  child: Text(
                    '/${widget.files.selection.page.scope.gitRoot} · ${_diffLabel(context)}',
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                Expanded(
                  child: MobileGitPatchView(
                    patch: _patch!.patch,
                    truncated: _patch!.truncated,
                  ),
                ),
              ],
            ),
    ),
  );
}
