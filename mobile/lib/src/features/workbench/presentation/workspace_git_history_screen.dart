import 'dart:math' as math;

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_browser_search.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_graph.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_compare_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_graph_gutter.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

enum _GitHistoryAction { details, changes, selectBase, compareWithBase }

/// Read-only, bounded commit history from HEAD or registered repository branches.
/// History never exposes arbitrary Git ref lookups or shell commands.
class WorkspaceGitHistoryScreen extends ConsumerStatefulWidget {
  const WorkspaceGitHistoryScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.workspaceName,
  });

  final String hostId;
  final String workspaceId;
  final String workspaceName;

  @override
  ConsumerState<WorkspaceGitHistoryScreen> createState() =>
      _WorkspaceGitHistoryScreenState();
}

class _WorkspaceGitHistoryScreenState
    extends ConsumerState<WorkspaceGitHistoryScreen> {
  static final Logger _logger = Logger('WorkspaceGitHistoryScreen');
  late Future<MobileWorkspaceGitHistory> _history;
  int _limit = 60;
  MobileGitBranchScope _scope = MobileGitBranchScope.head;
  final _search = TextEditingController();
  String? _comparisonBase;
  bool _showGraph = true;
  int _firstLane = 0;
  List<MobileWorkspaceGitCommit>? _graphSource;
  MobileGitGraphLayout? _graph;

  MobileGitGraphLayout _layout(List<MobileWorkspaceGitCommit> commits) {
    if (!identical(_graphSource, commits)) {
      _graphSource = commits;
      _graph = layoutMobileGitGraph(commits);
    }
    return _graph!;
  }

  Widget _graphTile({
    required MobileGitGraphRow? row,
    required int firstLane,
    required int visibleLanes,
    required Widget child,
  }) {
    if (row == null) return child;
    final width = MobileGitGraphGutter.laneWidth * visibleLanes;
    return Stack(
      key: ValueKey('graph-${row.commitId}'),
      children: [
        Padding(
          padding: EdgeInsets.only(left: width + 8),
          child: child,
        ),
        Positioned(
          left: 8,
          width: width,
          top: 0,
          bottom: 0,
          child: MobileGitGraphGutter(
            row: row,
            firstLane: firstLane,
            visibleLanes: visibleLanes,
          ),
        ),
      ],
    );
  }

  @override
  void initState() {
    super.initState();
    _history = _fetch();
  }

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  Future<MobileWorkspaceGitHistory> _fetch() async {
    final scope = _scope;
    final limit = _limit;
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      final result = scope == MobileGitBranchScope.head
          ? await client.loadWorkspaceGitHistory(
              widget.workspaceId,
              limit: limit,
            )
          : await client.loadWorkspaceGitBranchHistory(
              widget.workspaceId,
              scope: scope,
              limit: limit,
            );
      if (result.branchScope != scope.wireName) {
        throw StateError('Git history scope changed.');
      }
      return result;
    } on Object catch (error, trace) {
      _logger.warning('Could not load mobile Git history', error, trace);
      rethrow;
    }
  }

  Future<void> _refresh() async {
    final next = _fetch();
    setState(() => _history = next);
    try {
      await next;
    } on Object {
      // FutureBuilder displays the error and keeps RefreshIndicator usable.
    }
  }

  void _selectScope(MobileGitBranchScope scope) {
    if (scope == _scope) return;
    setState(() {
      _scope = scope;
      _comparisonBase = null;
      _firstLane = 0;
      _limit = 60;
      _history = _fetch();
    });
  }

  void _showDetails(MobileWorkspaceGitCommit commit) {
    final sha = commit.id;
    showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(commit.summary.isEmpty ? '(no subject)' : commit.summary),
        content: SizedBox(
          width: 560,
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                SelectableText(commit.message),
                const SizedBox(height: 12),
                SelectableText('Commit: $sha'),
                Text('Author: ${commit.author}'),
                Text('Date: ${_commitDate(commit.timestamp)}'),
                if (commit.parents.isNotEmpty)
                  SelectableText('Parents: ${commit.parents.join(', ')}'),
              ],
            ),
          ),
        ),
        actions: <Widget>[
          if (ref
                  .read(hostConnectionControllerProvider(widget.hostId))
                  .value
                  ?.supportsWorkspaceGitCompare ==
              true)
            TextButton(
              onPressed: () {
                Navigator.of(context).pop();
                _openComparison(
                  commit.parents.isEmpty ? null : commit.parents.first,
                  commit.id,
                );
              },
              child: const Text('Changes'),
            ),
          TextButton.icon(
            icon: const Icon(Icons.copy_outlined),
            label: const Text('Copy SHA'),
            onPressed: () {
              Clipboard.setData(ClipboardData(text: sha));
              Navigator.of(context).pop();
            },
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Close'),
          ),
        ],
      ),
    );
  }

  void _openComparison(String? base, String target) {
    Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceGitCompareScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          baseCommit: base,
          targetCommit: target,
          includeBranches: _scope != MobileGitBranchScope.head,
        ),
      ),
    );
  }

  void _handleHistoryAction(
    _GitHistoryAction action,
    MobileWorkspaceGitCommit commit,
  ) {
    switch (action) {
      case _GitHistoryAction.details:
        _showDetails(commit);
      case _GitHistoryAction.changes:
        _openComparison(
          commit.parents.isEmpty ? null : commit.parents.first,
          commit.id,
        );
      case _GitHistoryAction.selectBase:
        setState(() => _comparisonBase = commit.id);
      case _GitHistoryAction.compareWithBase:
        final base = _comparisonBase;
        if (base != null) _openComparison(base, commit.id);
    }
  }

  @override
  Widget build(BuildContext context) {
    final client = ref
        .watch(hostConnectionControllerProvider(widget.hostId))
        .value;
    final supportsBranches = client?.supportsWorkspaceGitBranchHistory == true;
    final canCompare =
        client?.supportsWorkspaceGitCompare == true &&
        (_scope == MobileGitBranchScope.head || supportsBranches);
    return Scaffold(
      appBar: AppBar(
        title: Text(
          'History: ${widget.workspaceName}',
          overflow: TextOverflow.ellipsis,
        ),
        actions: <Widget>[
          if (supportsBranches)
            PopupMenuButton<MobileGitBranchScope>(
              tooltip: 'Git branch scope',
              icon: const Icon(Icons.account_tree),
              onSelected: _selectScope,
              itemBuilder: (_) => [
                for (final scope in MobileGitBranchScope.values)
                  CheckedPopupMenuItem(
                    value: scope,
                    checked: scope == _scope,
                    child: Text(scope.label),
                  ),
              ],
            ),
          IconButton(
            tooltip: _showGraph ? 'Show commit list' : 'Show Git Graph',
            icon: Icon(
              _showGraph ? Icons.view_list : Icons.account_tree_outlined,
            ),
            onPressed: () => setState(() => _showGraph = !_showGraph),
          ),
          IconButton(
            tooltip: 'Refresh Git History',
            icon: const Icon(Icons.refresh),
            onPressed: _refresh,
          ),
        ],
      ),
      body: SafeArea(
        child: FutureBuilder<MobileWorkspaceGitHistory>(
          future: _history,
          builder: (context, snapshot) {
            if (snapshot.connectionState != ConnectionState.done) {
              return const Center(child: CircularProgressIndicator());
            }
            if (snapshot.hasError) {
              return Center(
                child: Padding(
                  padding: AleraTokens.contentPadding,
                  child: Text(
                    'Could not read commit history: ${snapshot.error}',
                  ),
                ),
              );
            }
            final history = snapshot.data;
            if (history == null) {
              return const Center(child: CircularProgressIndicator());
            }
            final commits = filterMobileGitCommits(
              history.commits,
              _search.text,
            );
            final graph = _layout(history.commits);
            final refsByCommit = <String, List<MobileWorkspaceGitRef>>{};
            for (final reference in history.refs) {
              (refsByCommit[reference.commitId] ??= []).add(reference);
            }
            final loadedIds = history.commits
                .map((commit) => commit.id)
                .toSet();
            final unloadedRefs = history.refs
                .where((reference) => !loadedIds.contains(reference.commitId))
                .length;
            final hasMore =
                history.truncated ?? history.commits.length >= _limit;
            final searching = _search.text.trim().isNotEmpty;
            final showGraph =
                _showGraph &&
                !searching &&
                graph.valid &&
                graph.rows.isNotEmpty;
            final visibleLanes = math.min(
              graph.laneCount,
              math.max(
                1,
                (MediaQuery.sizeOf(context).width *
                        0.30 /
                        MobileGitGraphGutter.laneWidth)
                    .floor(),
              ),
            );
            final maxOffset = math.max(0, graph.laneCount - visibleLanes);
            final firstLane = _firstLane.clamp(0, maxOffset);
            final graphByCommit = showGraph
                ? {for (final row in graph.rows) row.commitId: row}
                : const <String, MobileGitGraphRow>{};
            return RefreshIndicator(
              onRefresh: _refresh,
              child: ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: <Widget>[
                  Padding(
                    padding: AleraTokens.contentPadding,
                    child: Text(
                      _scope == MobileGitBranchScope.head
                          ? 'Branch: ${history.branch} · latest ${history.commits.length} commits'
                          : '${_scope.label} · ${history.refs.length} refs · ${history.commits.length} commits',
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ),
                  if (_scope != MobileGitBranchScope.head &&
                      history.refs.isNotEmpty)
                    Padding(
                      padding: AleraTokens.contentPadding,
                      child: Text(
                        'Branch tips outside loaded history: $unloadedRefs. Remote refs are local snapshots, not fetched live.',
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                    ),
                  Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: AleraTokens.space12,
                    ),
                    child: AleraSearchField(
                      controller: _search,
                      hintText: 'Search commits, author, SHA',
                      dense: true,
                      onChanged: (_) => setState(() {}),
                    ),
                  ),
                  if (_search.text.trim().isNotEmpty)
                    Padding(
                      padding: AleraTokens.contentPadding,
                      child: Text(
                        '${commits.length} / ${history.commits.length} loaded commits',
                      ),
                    ),
                  if (_showGraph && searching)
                    const Padding(
                      padding: AleraTokens.contentPadding,
                      child: Text(
                        'Search results use list view to preserve graph topology.',
                      ),
                    )
                  else if (_showGraph && !graph.valid)
                    const Padding(
                      padding: AleraTokens.contentPadding,
                      child: Text(
                        'Graph unavailable: history is not in topological order.',
                      ),
                    )
                  else if (showGraph)
                    Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: AleraTokens.space12,
                      ),
                      child: Row(
                        children: [
                          Expanded(
                            child: Text(
                              '${_scope == MobileGitBranchScope.head ? 'HEAD' : _scope.label} graph · ${graph.laneCount} lanes',
                              style: Theme.of(context).textTheme.bodySmall,
                            ),
                          ),
                          if (maxOffset > 0) ...[
                            IconButton(
                              tooltip: 'Previous graph lanes',
                              icon: const Icon(Icons.chevron_left),
                              onPressed: firstLane == 0
                                  ? null
                                  : () => setState(
                                      () => _firstLane = math.max(
                                        0,
                                        firstLane - visibleLanes,
                                      ),
                                    ),
                            ),
                            Text(
                              '${firstLane + 1}-${firstLane + visibleLanes}',
                            ),
                            IconButton(
                              tooltip: 'Next graph lanes',
                              icon: const Icon(Icons.chevron_right),
                              onPressed: firstLane == maxOffset
                                  ? null
                                  : () => setState(
                                      () => _firstLane = math.min(
                                        maxOffset,
                                        firstLane + visibleLanes,
                                      ),
                                    ),
                            ),
                          ],
                        ],
                      ),
                    ),
                  if (canCompare && _comparisonBase != null)
                    ListTile(
                      leading: const Icon(Icons.compare_arrows),
                      title: Text(
                        'Compare from ${_shortSha(_comparisonBase!)}',
                      ),
                      subtitle: const Text(
                        'Choose another commit and select Compare.',
                      ),
                      trailing: TextButton(
                        onPressed: () => setState(() => _comparisonBase = null),
                        child: const Text('Clear'),
                      ),
                    ),
                  if (history.commits.isEmpty)
                    const ListTile(
                      leading: Icon(Icons.history),
                      title: Text('No commits'),
                    ),
                  if (history.commits.isNotEmpty && commits.isEmpty)
                    const ListTile(title: Text('No matching loaded commits')),
                  for (final commit in commits)
                    _graphTile(
                      row: graphByCommit[commit.id],
                      firstLane: firstLane,
                      visibleLanes: visibleLanes,
                      child: ListTile(
                        key: ValueKey<String>(commit.id),
                        leading: showGraph ? null : const Icon(Icons.commit),
                        title: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            if (refsByCommit[commit.id] case final references?)
                              Tooltip(
                                message: references
                                    .map(
                                      (r) =>
                                          '${r.remote ? 'Remote' : 'Local'}: ${r.name}',
                                    )
                                    .join('\n'),
                                child: Text(
                                  references
                                      .map(
                                        (r) =>
                                            '${r.favorite ? '★ ' : ''}${r.name}',
                                      )
                                      .join(' · '),
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: Theme.of(context).textTheme.labelMedium
                                      ?.copyWith(
                                        color: Theme.of(context)
                                            .colorScheme
                                            .primary,
                                      ),
                                ),
                              ),
                            Text(
                              commit.summary.isEmpty
                                  ? '(no subject)'
                                  : commit.summary,
                              maxLines: 2,
                              overflow: TextOverflow.ellipsis,
                            ),
                          ],
                        ),
                        subtitle: Text(
                          '${_shortSha(commit.id)} · ${commit.author}\n${_commitDate(commit.timestamp)}',
                        ),
                        isThreeLine: true,
                        trailing: canCompare
                            ? PopupMenuButton<_GitHistoryAction>(
                                tooltip: 'Git commit actions',
                                onSelected: (action) =>
                                    _handleHistoryAction(action, commit),
                                itemBuilder: (_) =>
                                    <PopupMenuEntry<_GitHistoryAction>>[
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.details,
                                        child: Text('Commit details'),
                                      ),
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.changes,
                                        child: Text('Changes in this commit'),
                                      ),
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.selectBase,
                                        child: Text(
                                          'Select as comparison base',
                                        ),
                                      ),
                                      if (_comparisonBase != null &&
                                          _comparisonBase != commit.id)
                                        const PopupMenuItem(
                                          value:
                                              _GitHistoryAction.compareWithBase,
                                          child: Text(
                                            'Compare with selected base',
                                          ),
                                        ),
                                    ],
                              )
                            : const Icon(Icons.chevron_right),
                        onTap: () => _showDetails(commit),
                        onLongPress: canCompare
                            ? () => setState(() => _comparisonBase = commit.id)
                            : null,
                      ),
                    ),
                  if (showGraph && graph.continuingLanes > 0)
                    Padding(
                      padding: AleraTokens.contentPadding,
                      child: Text(
                        '${graph.continuingLanes} graph lanes continue beyond loaded history.',
                      ),
                    ),
                  if (_limit < 100 && hasMore)
                    ListTile(
                      leading: const Icon(Icons.expand_more),
                      title: const Text('Show up to 100 commits'),
                      onTap: () {
                        _limit = 100;
                        _refresh();
                      },
                    ),
                  if (_limit == 100 && hasMore)
                    const Padding(
                      padding: AleraTokens.contentPadding,
                      child: Text('Showing the latest 100 commits.'),
                    ),
                ],
              ),
            );
          },
        ),
      ),
    );
  }

  String _shortSha(String sha) => sha.length > 8 ? sha.substring(0, 8) : sha;

  String _commitDate(int seconds) =>
      DateTime.fromMillisecondsSinceEpoch(seconds * 1000).toLocal().toString();
}
