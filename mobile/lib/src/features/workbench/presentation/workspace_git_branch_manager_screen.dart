import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_compare_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

enum _BranchFilter { all, available, merged }

class WorkspaceGitBranchManagerScreen extends ConsumerStatefulWidget {
  const WorkspaceGitBranchManagerScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    this.workspaceName,
  });
  final String hostId;
  final String workspaceId;
  final String? workspaceName;

  @override
  ConsumerState<WorkspaceGitBranchManagerScreen> createState() =>
      _WorkspaceGitBranchManagerScreenState();
}

class _WorkspaceGitBranchManagerScreenState
    extends ConsumerState<WorkspaceGitBranchManagerScreen> {
  final _query = TextEditingController();
  _BranchFilter _filter = _BranchFilter.all;
  MobileLocalBranchCatalog? _catalog;
  MobileWorkspaceClient? _connection;
  String? _notice;
  bool _loading = true;
  bool _reviewing = false;
  bool _mutating = false;

  bool get _busy => _loading || _reviewing || _mutating;
  bool _current(MobileWorkspaceClient connection) =>
      mounted &&
      identical(
        ref.read(workspaceClientProvider(widget.hostId)).asData?.value,
        connection,
      );

  @override
  void initState() {
    super.initState();
    unawaited(_reload());
  }

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _reload() async {
    setState(() {
      _loading = true;
      _catalog = null;
      _connection = null;
      _notice = null;
    });
    try {
      final connection = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (!_current(connection) ||
          connection is! MobileWorkspaceGitBranchManageClient ||
          !(connection as MobileWorkspaceGitBranchManageClient)
              .supportsWorkspaceGitBranchManage) {
        throw StateError('Branch management unavailable');
      }
      final catalog = await (connection as MobileWorkspaceGitBranchManageClient)
          .loadWorkspaceGitBranches(widget.workspaceId);
      if (!_current(connection) || catalog.workspaceId != widget.workspaceId) {
        throw StateError('Workspace changed');
      }
      setState(() {
        _catalog = catalog;
        _connection = connection;
      });
    } on Object {
      if (mounted) {
        setState(
          () => _notice = 'Could not load local branches. Check the paired Host and refresh.',
        );
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _copy(MobileLocalBranch source, {bool commitId = false}) async {
    final connection = _connection;
    if (_busy ||
        connection == null ||
        !_current(connection) ||
        _catalog?.find(source.name)?.matches(source) != true) {
      return;
    }
    try {
      await Clipboard.setData(
        ClipboardData(text: commitId ? source.oid : source.name),
      );
      if (mounted) {
        setState(
          () => _notice = commitId ? 'Commit ID copied' : 'Branch name copied',
        );
      }
    } on Object {
      if (mounted) {
        setState(
          () => _notice = commitId
              ? 'Could not copy commit ID'
              : 'Could not copy branch name',
        );
      }
    }
  }

  bool _canBrowseHistory(MobileWorkspaceClient? connection) =>
      connection is MobileRuntimeClient &&
      connection.supportsWorkspaceGitHistory &&
      connection.supportsWorkspaceGitBranchHistory &&
      connection.supportsWorkspaceGitHistoryPaging;

  bool _canCompare(MobileWorkspaceClient? connection) =>
      connection is MobileRuntimeClient &&
      connection.supportsWorkspaceGitBranchHistory &&
      connection.supportsWorkspaceGitCompare;

  Future<void> _browse(
    MobileLocalBranch source, {
    required bool history,
  }) async {
    final observed = _catalog;
    final connection = _connection;
    if (_busy ||
        observed == null ||
        connection == null ||
        !_current(connection) ||
        connection is! MobileWorkspaceGitBranchManageClient ||
        observed.find(source.name)?.matches(source) != true ||
        (history
            ? !_canBrowseHistory(connection)
            : !_canCompare(connection) || source.oid == observed.headOid)) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _reviewing = true;
      _notice = null;
    });
    try {
      final fresh = await (connection as MobileWorkspaceGitBranchManageClient)
          .loadWorkspaceGitBranches(widget.workspaceId);
      if (!mounted) return;
      if (!_current(connection) ||
          !identical(_catalog, observed) ||
          !observed.sameHead(fresh) ||
          fresh.find(source.name)?.oid != source.oid ||
          ModalRoute.of(context)?.isCurrent != true) {
        throw StateError('Branch changed');
      }
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => history
              ? WorkspaceGitHistoryScreen(
                  hostId: widget.hostId,
                  workspaceId: widget.workspaceId,
                  workspaceName: widget.workspaceName ?? widget.workspaceId,
                  initialScope: MobileGitBranchScope.all,
                  initialBranch: MobileGitSelectedBranch(
                    name: source.name,
                    remote: false,
                  ),
                )
              : WorkspaceGitCompareScreen(
                  hostId: widget.hostId,
                  workspaceId: widget.workspaceId,
                  baseCommit: fresh.headOid,
                  targetCommit: source.oid,
                  includeBranches: true,
                ),
        ),
      );
    } on Object {
      if (mounted) {
        setState(() {
          _notice = 'Branch selection changed or could not be verified. Refresh branches.';
        });
      }
    } finally {
      if (mounted) setState(() => _reviewing = false);
    }
  }

  bool _canName(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch source,
    MobileLocalBranchAction action,
  ) =>
      catalog.canMutate &&
      validMobileLocalBranchName(source.name) &&
      (action == MobileLocalBranchAction.create
          ? catalog.items.length < mobileBranchCatalogLimit
          : !source.protected &&
                source.name != catalog.branch &&
                source.name != 'main' &&
                source.name != 'master');

  Future<void> _review(
    MobileLocalBranch source,
    MobileLocalBranchAction action,
  ) async {
    final observed = _catalog;
    final connection = _connection;
    if (_busy ||
        observed == null ||
        connection == null ||
        !_current(connection) ||
        connection is! MobileWorkspaceGitBranchManageClient ||
        !(connection as MobileWorkspaceGitBranchManageClient)
            .supportsWorkspaceGitBranchManage ||
        observed.find(source.name)?.matches(source) != true ||
        (action == MobileLocalBranchAction.delete
            ? !observed.permits(action, source)
            : !_canName(observed, source, action))) {
      return;
    }
    final client = connection as MobileWorkspaceGitBranchManageClient;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => _reviewing = true);
    try {
      String? newName;
      if (action == MobileLocalBranchAction.delete) {
        final confirmed = await showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            title: const Text('Delete merged branch?'),
            scrollable: true,
            content: Text(
              'Remove the local branch "${source.name}" at ${source.oid} only if its commits are reachable from ${observed.branch} (${observed.headOid.substring(0, 12)}). No force delete, remote deletion, or worktree changes.',
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: const Text('Cancel'),
              ),
              FilledButton(
                onPressed: () => Navigator.pop(context, true),
                child: const Text('Delete branch'),
              ),
            ],
          ),
        );
        if (confirmed != true) return;
      } else {
        newName = await Navigator.of(context).push<String>(
          MaterialPageRoute(
            builder: (_) => _BranchNameScreen(
              catalog: observed,
              source: source,
              action: action,
            ),
          ),
        );
        if (newName == null) return;
      }
      if (!mounted ||
          !_current(connection) ||
          !identical(_catalog, observed) ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      setState(() {
        _reviewing = false;
        _mutating = true;
        _notice = null;
      });
      // Fresh exact branch and workspace identity before a mutation. The
      // Host independently repeats these guards under its Git write gate.
      final fresh = await client.loadWorkspaceGitBranches(widget.workspaceId);
      if (!_current(connection) ||
          !observed.sameHead(fresh) ||
          fresh.find(source.name)?.matches(source) != true ||
          !fresh.permits(action, source, newBranch: newName)) {
        throw StateError('Branch changed');
      }
      final result = await client.mutateWorkspaceGitBranch(
        fresh,
        action,
        source,
        newBranch: newName,
      );
      if (!_current(connection)) throw StateError('Connection changed');
      if (!fresh.sameHead(result) ||
          result.truncated ||
          result.operationInProgress ||
          (action == MobileLocalBranchAction.create
              ? result.find(source.name)?.oid != source.oid
              : result.find(source.name) != null) ||
          (action != MobileLocalBranchAction.delete &&
              result.find(newName!)?.oid != source.oid)) {
        throw StateError('Branch receipt changed');
      }
      setState(() {
        _catalog = result;
        _notice = switch (action) {
          MobileLocalBranchAction.create =>
            'Created $newName. Current checkout unchanged.',
          MobileLocalBranchAction.rename =>
            'Renamed ${source.name} to $newName.',
          MobileLocalBranchAction.delete => 'Deleted ${source.name}.',
        };
        if (newName != null) {
          _query.text = newName;
          _filter = _BranchFilter.all;
        }
      });
    } on Object {
      if (mounted) {
        setState(() {
          _catalog = null;
          _connection = null;
          _notice = 'Branch operation not confirmed. Refresh and review before retrying.';
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _reviewing = false;
          _mutating = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final connection = ref
        .watch(workspaceClientProvider(widget.hostId))
        .asData
        ?.value;
    final catalog = connection != null && identical(connection, _connection)
        ? _catalog
        : null;
    final all = catalog?.items ?? const <MobileLocalBranch>[];
    final needle = _query.text.trim().toLowerCase();
    final visible = all
        .where(
          (item) =>
              (item.name.toLowerCase().contains(needle) ||
                  item.oid.contains(needle)) &&
              switch (_filter) {
                _BranchFilter.all => true,
                _BranchFilter.available => !item.protected,
                _BranchFilter.merged => item.merged && !item.protected,
              },
        )
        .toList();
    final current = catalog?.find(catalog.branch);
    return PopScope(
      canPop: !_mutating,
      child: Scaffold(
        appBar: AppBar(
          title: const Text('Local branches'),
          actions: [
            IconButton(
              tooltip: 'Refresh branches',
              onPressed: _busy ? null : _reload,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: CustomScrollView(
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            slivers: [
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.all(12),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (catalog != null) ...[
                        Text(
                          'Current: ${catalog.branch} · ${catalog.headOid.substring(0, 12)}',
                          style: Theme.of(context).textTheme.titleSmall,
                        ),
                        const Text(
                          'Local branches shared by all worktrees. No checkout or remote changes.',
                        ),
                        const SizedBox(height: 8),
                        FilledButton.icon(
                          onPressed:
                              !_busy &&
                                  current != null &&
                                  _canName(
                                    catalog,
                                    current,
                                    MobileLocalBranchAction.create,
                                  )
                              ? () => _review(
                                  current,
                                  MobileLocalBranchAction.create,
                                )
                              : null,
                          icon: const Icon(Icons.add),
                          label: const Text('New branch from HEAD'),
                        ),
                        const SizedBox(height: 8),
                        TextField(
                          controller: _query,
                          readOnly: _busy,
                          textInputAction: TextInputAction.search,
                          onChanged: (_) => setState(() {}),
                          decoration: InputDecoration(
                            hintText: 'Find local branch or commit',
                            prefixIcon: const Icon(Icons.search),
                            suffixIcon: _query.text.isEmpty
                                ? null
                                : IconButton(
                                    tooltip: 'Clear branch filter',
                                    onPressed: _busy
                                        ? null
                                        : () => setState(_query.clear),
                                    icon: const Icon(Icons.clear),
                                  ),
                          ),
                        ),
                        Wrap(
                          spacing: 6,
                          children: [
                            for (final filter in _BranchFilter.values)
                              ChoiceChip(
                                label: Text(switch (filter) {
                                  _BranchFilter.all => 'All',
                                  _BranchFilter.available => 'Unused',
                                  _BranchFilter.merged => 'Merged',
                                }),
                                selected: _filter == filter,
                                onSelected: _busy
                                    ? null
                                    : (_) => setState(() => _filter = filter),
                              ),
                          ],
                        ),
                        Text('${visible.length} of ${all.length} branches'),
                        if (catalog.truncated)
                          const Text(
                            'Showing up to 512 branches. Refresh from the Host; editing requires a complete catalog.',
                          ),
                        if (catalog.operationInProgress)
                          const Text(
                            'Finish the current Git operation before changing branches.',
                          ),
                      ],
                      if (_catalog != null && catalog == null)
                        const Text(
                          'Host connection changed. Refresh branches.',
                        ),
                      if (_notice != null)
                        Padding(
                          padding: const EdgeInsets.only(top: 8),
                          child: Text(_notice!),
                        ),
                      if (_loading || _mutating)
                        const LinearProgressIndicator(),
                    ],
                  ),
                ),
              ),
              if (catalog == null || visible.isEmpty)
                SliverToBoxAdapter(
                  child: Padding(
                    padding: const EdgeInsets.all(16),
                    child: Center(
                      child: Text(
                        _loading
                            ? 'Loading branches…'
                            : catalog == null
                            ? 'Refresh branch list'
                            : 'No matching local branches',
                      ),
                    ),
                  ),
                )
              else
                SliverList.builder(
                  itemCount: visible.length,
                  itemBuilder: (context, index) {
                    final item = visible[index];
                    final selected = item.name == catalog.branch;
                    return ListTile(
                      key: ValueKey('local-branch-${item.name}'),
                      leading: Icon(
                        selected
                            ? Icons.check_circle_outline
                            : Icons.account_tree_outlined,
                      ),
                      title: Text(
                        item.name,
                        maxLines: 3,
                        overflow: TextOverflow.ellipsis,
                      ),
                      subtitle: Text(
                        [
                          item.oid.substring(0, 12),
                          if (selected)
                            'Current'
                          else if (item.protected)
                            'In use / protected',
                          if (item.merged) 'Merged into HEAD' else 'Unmerged',
                        ].join(' · '),
                      ),
                      trailing: PopupMenuButton<String>(
                        tooltip: 'Actions for ${item.name}',
                        enabled: !_busy,
                        onSelected: (value) {
                          if (value == 'copy') {
                            unawaited(_copy(item));
                          } else if (value == 'copyCommit') {
                            unawaited(_copy(item, commitId: true));
                          } else if (value == 'history' || value == 'compare') {
                            unawaited(
                              _browse(item, history: value == 'history'),
                            );
                          } else {
                            unawaited(
                              _review(
                                item,
                                MobileLocalBranchAction.values.byName(value),
                              ),
                            );
                          }
                        },
                        itemBuilder: (_) => [
                          if (_canBrowseHistory(connection))
                            const PopupMenuItem(
                              value: 'history',
                              child: Text('View branch history'),
                            ),
                          if (_canCompare(connection))
                            PopupMenuItem(
                              value: 'compare',
                              enabled: item.oid != catalog.headOid,
                              child: const Text('Compare with current HEAD'),
                            ),
                          const PopupMenuItem(
                            value: 'copy',
                            child: Text('Copy branch name'),
                          ),
                          const PopupMenuItem(
                            value: 'copyCommit',
                            child: Text('Copy full commit ID'),
                          ),
                          PopupMenuItem(
                            value: 'create',
                            enabled: _canName(
                              catalog,
                              item,
                              MobileLocalBranchAction.create,
                            ),
                            child: const Text('Create branch from here'),
                          ),
                          PopupMenuItem(
                            value: 'rename',
                            enabled: _canName(
                              catalog,
                              item,
                              MobileLocalBranchAction.rename,
                            ),
                            child: const Text('Rename branch'),
                          ),
                          PopupMenuItem(
                            value: 'delete',
                            enabled: catalog.permits(
                              MobileLocalBranchAction.delete,
                              item,
                            ),
                            child: const Text('Delete merged branch'),
                          ),
                        ],
                      ),
                    );
                  },
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _BranchNameScreen extends StatefulWidget {
  const _BranchNameScreen({
    required this.catalog,
    required this.source,
    required this.action,
  });
  final MobileLocalBranchCatalog catalog;
  final MobileLocalBranch source;
  final MobileLocalBranchAction action;

  @override
  State<_BranchNameScreen> createState() => _BranchNameScreenState();
}

class _BranchNameScreenState extends State<_BranchNameScreen> {
  late final _name = TextEditingController(
    text: widget.action == MobileLocalBranchAction.rename
        ? widget.source.name
        : '',
  );

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final create = widget.action == MobileLocalBranchAction.create;
    final label = create ? 'Create branch' : 'Rename branch';
    final name = _name.text;
    final valid = widget.catalog.permits(
      widget.action,
      widget.source,
      newBranch: name,
    );
    final error =
        name.isEmpty ||
            (widget.action == MobileLocalBranchAction.rename &&
                name == widget.source.name)
        ? null
        : !validMobileLocalBranchName(name)
        ? 'Invalid Git branch name'
        : widget.catalog.find(name) != null
        ? 'Branch already exists'
        : null;
    return Scaffold(
      appBar: AppBar(title: Text(label)),
      body: SafeArea(
        child: LayoutBuilder(
          builder: (context, constraints) {
            final confirm = FilledButton(
              onPressed: valid ? () => Navigator.pop(context, name) : null,
              child: Text(label),
            );
            final compact = constraints.maxHeight < 180;
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Expanded(
                  child: SingleChildScrollView(
                    padding: const EdgeInsets.all(12),
                    keyboardDismissBehavior:
                        ScrollViewKeyboardDismissBehavior.onDrag,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Text(
                          'Source: ${widget.source.name}',
                          style: Theme.of(context).textTheme.titleMedium,
                        ),
                        SelectableText(widget.source.oid),
                        const SizedBox(height: 12),
                        Text(
                          create
                              ? 'Create a new local branch at this exact commit. The current branch, index and working files stay unchanged.'
                              : 'Rename the selected unused local branch, retaining its commit and tracking configuration. Existing worktrees are protected.',
                        ),
                        const SizedBox(height: 16),
                        TextField(
                          controller: _name,
                          autofocus: true,
                          autocorrect: false,
                          enableSuggestions: false,
                          textCapitalization: TextCapitalization.none,
                          textInputAction: TextInputAction.done,
                          onChanged: (_) => setState(() {}),
                          onSubmitted: (_) =>
                              FocusManager.instance.primaryFocus?.unfocus(),
                          decoration: InputDecoration(
                            labelText: 'New branch name',
                            errorText: error,
                            hintText: 'feature/my-change',
                          ),
                        ),
                        if (compact) ...[const SizedBox(height: 12), confirm],
                      ],
                    ),
                  ),
                ),
                if (!compact)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
                    child: confirm,
                  ),
              ],
            );
          },
        ),
      ),
    );
  }
}
