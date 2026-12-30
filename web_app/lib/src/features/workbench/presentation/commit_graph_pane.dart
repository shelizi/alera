import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/branch_comparison.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branches.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/application/workspace_merge.dart';
import 'package:alera_web/src/features/workbench/domain/graph_options.dart';
import 'package:alera_web/src/features/workbench/domain/merged_branches.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/branch_view_menu.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_graph_list.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_menu.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_row.dart';
import 'package:alera_web/src/features/workbench/presentation/compare_branches_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/history_bar.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The commits of the repository with room for the whole graph.
class const CommitGraphPane({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final ValueChanged<WorkbenchDocument> onOpen,

  /// Only to look at, for a worktree that is not the open one.
  final bool readOnly = false,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<CommitGraphPane> createState() => _CommitGraphPaneState();
}

class _CommitGraphPaneState extends ConsumerState<CommitGraphPane> {
  static const _wideFrom = 640.0;
  static const _labelsFrom = 700.0;

  late final _store = ref.read(pageStateStoreProvider);
  late final _storeKey = 'graph/${widget.runtimeId}/${widget.workspaceId}';
  late GraphOptions _options =
      _store.restore(_storeKey, GraphOptions.fromJson) ?? const GraphOptions();
  bool _busy = false;

  /// The commits as drawn last, and what they were made of.
  (List<MobileWorkspaceGitCommit>, Set<String>?)? _drawnFrom;
  List<MobileWorkspaceGitCommit> _drawn = const [];

  WorkspaceHistoryProvider get _history => workspaceHistoryProvider(
    widget.runtimeId,
    widget.workspaceId,
    view: _options.view,
  );

  BranchNamesProvider get _names =>
      branchNamesProvider(widget.runtimeId, widget.workspaceId);

  Future<void> _run(Future<String?> Function() change) async {
    await _try(change);
    if (!mounted) return;
    refreshWorkspaceFiles(ref.invalidate);
    ref
      ..invalidate(workspaceMergeStateProvider)
      ..invalidate(workspaceHistoryProvider)
      ..invalidate(branchNamesProvider);
  }

  Future<void> _try(Future<String?> Function() action) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      final notice = await action();
      if (mounted && notice != null) showError(context, notice);
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _show(GraphOptions options) {
    setState(() => _options = options);
    _store.write(_storeKey, options.toJson());
  }

  void _menu(MobileWorkspaceGitCommit commit, Offset position) {
    final client = ref.read(hostConnectionProvider(widget.runtimeId)).value;
    if (client == null) return;
    CommitMenu(
      context: context,
      git: .new(client: client, workspaceId: widget.workspaceId),
      run: _run,
      readOnly: widget.readOnly,
    ).show(commit, position);
  }

  Future<void> _favorite(
    String projectId,
    String branch, {
    required bool favorite,
  }) => _try(() async {
    final provider = branchFavoritesProvider(widget.runtimeId, projectId);
    final client = await ref.read(
      hostConnectionProvider(widget.runtimeId).future,
    );
    final shown = await ref.read(provider.future);
    if (shown == null) return null;
    await client.compareAndSetProjectGitFavorites(
      projectId: projectId,
      expected: shown,
      value: [
        for (final name in shown.branches)
          if (name != branch) name,
        if (favorite) branch,
      ],
    );
    ref.invalidate(provider);
    return null;
  });

  Future<void> _compare(
    List<MobileWorkspaceGitRef> branches,
    String? current,
  ) async {
    if (branches.length < 2) {
      return showError(
        context,
        'At least two Git branches are required to compare.',
      );
    }
    final chosen = await askComparedBranches(
      context,
      branches: branches,
      current: current,
    );
    if (chosen == null || !mounted) return;
    await _try(() async {
      final client = await ref.read(
        hostConnectionProvider(widget.runtimeId).future,
      );
      final (:base, :head) = chosen;
      final comparison = await compareBranches(
        client,
        widget.workspaceId,
        base: .new(name: base.name, remote: base.remote),
        head: .new(name: head.name, remote: head.remote),
      );
      if (mounted) widget.onOpen(comparison);
      return null;
    });
  }

  /// What the branch merged branches are measured by contains. Null shows them
  /// all.
  Set<String>? _mergedCommits(
    List<MobileWorkspaceGitCommit> commits,
    List<MobileWorkspaceGitRef> branches,
    String? current,
  ) {
    if (!_options.hidesMerged) return null;
    final name = _options.mergedInto ?? current;
    final named = branches.where((branch) => branch.name == name);
    final target =
        named.where((branch) => !branch.remote).firstOrNull ??
        named.firstOrNull;
    if (target == null) return null;
    final tip = target.commitId;
    var parents = parentsOf(commits);
    // Favorites can leave out the way from there to them.
    if (_options.view == favoriteHistory && !parents.containsKey(tip)) {
      parents = {
        ...?ref
            .watch(
              branchParentsProvider(
                widget.runtimeId,
                widget.workspaceId,
                branch: target.name,
                remote: target.remote,
                tip: tip,
              ),
            )
            .value,
        ...parents,
      };
    }
    return reachableFrom(tip, parents);
  }

  /// [commits] with everything merged on one lane, if that is asked for.
  List<MobileWorkspaceGitCommit> _arranged(
    List<MobileWorkspaceGitCommit> commits,
    Set<String>? merged,
    String? target,
  ) {
    final one =
        merged != null &&
        _options.merged == .hideGraph &&
        commits.any((commit) => commit.id == target);
    final from = (commits, one ? merged : null);
    final before = _drawnFrom;
    if (before == null ||
        !identical(before.$1, from.$1) ||
        before.$2?.length != from.$2?.length ||
        !(before.$2?.containsAll(from.$2!) ?? true)) {
      _drawnFrom = from;
      _drawn = one ? onOneLane(commits, merged) : commits;
    }
    return _drawn;
  }

  @override
  Widget build(BuildContext context) {
    final provider = _history;
    final history = ref.watch(provider);
    final shown = history.value;
    // The history of all branches comes with their names.
    final names = _options.view == allHistory
        ? shown
        : ref.watch(_names).value ?? shown;
    final branches = names?.refs ?? const <MobileWorkspaceGitRef>[];
    final current = names?.branch;
    final projectId = ref.watch(
      hostCatalogProvider(widget.runtimeId).select(
        (catalog) => catalog.value?.workspaces
            .where((workspace) => workspace.id == widget.workspaceId)
            .firstOrNull
            ?.projectId,
      ),
    );
    // The stars are shared, so only the open worktree changes them.
    final favorites = projectId == null || widget.readOnly
        ? null
        : branchFavoritesProvider(widget.runtimeId, projectId);
    if (favorites != null) {
      ref.listen(favorites.select((value) => value.value?.branches), (
        before,
        after,
      ) {
        if (before == null || after == null) return;
        ref.invalidate(
          workspaceHistoryProvider(
            widget.runtimeId,
            widget.workspaceId,
            view: favoriteHistory,
          ),
        );
      });
    }
    final starred = favorites == null ? null : ref.watch(favorites).value;
    return LayoutBuilder(
      builder: (context, box) => Column(
        crossAxisAlignment: .stretch,
        children: [
          HistoryBar(
            title: context.tr('Commits'),
            count: shown?.commits.length,
            more: shown?.nextCursor != null,
            busy: _busy || history.isLoading,
            onRefresh: () => ref
              ..invalidate(provider)
              ..invalidate(_names)
              ..invalidate(branchFavoritesProvider),
            view: BranchViewMenu(
              options: _options,
              current: current,
              branches: branches,
              favorites: starred?.branches.toSet(),
              onChanged: _show,
              onFavorite: (branch, {required favorite}) =>
                  unawaited(_favorite(projectId!, branch, favorite: favorite)),
            ),
            actions: [
              MergedBranchesMenu(
                value: _options.merged,
                onChanged: (merged) => _show(_options.showMerged(merged)),
              ),
              if (_options.hidesMerged)
                MergedIntoMenu(
                  current: current,
                  value: _options.mergedInto,
                  branches: branches,
                  onChanged: (branch) => _show(
                    _options.mergeInto(branch == current ? null : branch),
                  ),
                ),
              _compareButton(
                labelled: box.maxWidth >= _labelsFrom,
                onPressed: _busy || names == null
                    ? null
                    : () => unawaited(_compare(branches, current)),
              ),
            ],
          ),
          Expanded(
            child: switch (history) {
              AsyncValue(isLoading: false, error: final error?) =>
                SingleChildScrollView(
                  padding: const EdgeInsets.all(AleraTokens.space12),
                  child: Tr(errorText(error)),
                ),
              AsyncValue(value: final value?) when value.commits.isEmpty =>
                AleraEmptyState(
                  message: context.tr(
                    _options.view == favoriteHistory
                        ? 'No favorite branch commits'
                        : 'No commits yet.',
                  ),
                ),
              AsyncValue(value: final value?) => _list(
                value,
                branches,
                current,
                wide: box.maxWidth >= _wideFrom,
              ),
              _ => const Center(child: ManagementSpinner.indeterminate()),
            },
          ),
        ],
      ),
    );
  }

  Widget _compareButton({
    required bool labelled,
    required VoidCallback? onPressed,
  }) {
    const icon = Icon(LucideIcons.gitCompareArrows, size: AleraTokens.space16);
    final style = OutlinedButton.styleFrom(
      minimumSize: const Size(36, AleraTokens.space32),
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
    );
    return labelled
        ? OutlinedButton.icon(
            style: style,
            onPressed: onPressed,
            icon: icon,
            label: const Tr('Compare Branches'),
          )
        : Tooltip(
            message: context.tr('Compare Branches'),
            child: OutlinedButton(
              style: style,
              onPressed: onPressed,
              child: icon,
            ),
          );
  }

  Widget _list(
    MobileWorkspaceGitHistory history,
    List<MobileWorkspaceGitRef> branches,
    String? current, {
    required bool wide,
  }) {
    final commits = history.commits;
    final merged = _mergedCommits(commits, branches, current);
    final target = _options.mergedInto ?? current;
    // One branch is shown with the names of all the others on it.
    final named = _options.view == favoriteHistory ? history.refs : branches;
    final sync = ref
        .watch(workspaceSyncStateProvider(widget.runtimeId, widget.workspaceId))
        .value;
    final view = _options.view;
    final storageKey =
        '$_storeKey/${view.scope.name}/${view.branch}/${view.remote}';
    return CommitGraphList(
      key: ValueKey(storageKey),
      commits: _arranged(
        commits,
        merged,
        branches.where((branch) => branch.name == target).firstOrNull?.commitId,
      ),
      refs: refsByCommit(
        merged == null
            ? named
            : named.where(
                (branch) =>
                    branch.name == target || !merged.contains(branch.commitId),
              ),
      ),
      head:
          sync?.headOid ??
          branches
              .where((branch) => !branch.remote && branch.name == current)
              .firstOrNull
              ?.commitId,
      showHead: _options.view == allHistory,
      more: history.nextCursor != null,
      onMore: ref.read(_history.notifier).loadMore,
      wide: wide,
      storageKey: storageKey,
      onOpen: (commit) => widget.onOpen(
        .changesOf(commit.id, baseCommit: commit.parents.firstOrNull),
      ),
      onMenu: _menu,
    );
  }
}
