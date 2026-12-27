import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/application/workspace_merge.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_list.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The commits of the repository with room for the whole graph.
class const CommitGraphPane({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<CommitGraphPane> createState() => _CommitGraphPaneState();
}

class _CommitGraphPaneState extends ConsumerState<CommitGraphPane> {
  static const _wideFrom = 640.0;

  late final _store = ref.read(pageStateStoreProvider);
  late final _storeKey = 'graph/${widget.runtimeId}/${widget.workspaceId}';
  late bool _allBranches = _store.read(_storeKey) != 'head';
  bool _busy = false;

  Future<void> _run(Future<String?> Function() change) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      final notice = await change();
      if (mounted && notice != null) showError(context, notice);
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        refreshWorkspaceFiles(ref.invalidate);
        ref
          ..invalidate(workspaceMergeStateProvider)
          ..invalidate(workspaceHistoryProvider);
      }
    }
  }

  void _show({required bool allBranches}) {
    setState(() => _allBranches = allBranches);
    _store.write(_storeKey, allBranches ? null : 'head');
  }

  @override
  Widget build(BuildContext context) {
    final provider = workspaceHistoryProvider(
      widget.runtimeId,
      widget.workspaceId,
      allBranches: _allBranches,
    );
    final history = ref.watch(provider);
    return LayoutBuilder(
      builder: (context, box) => Column(
        crossAxisAlignment: .stretch,
        children: [
          _HistoryBar(
            title: context.tr('Commits'),
            count: history.value?.commits.length,
            more: history.value?.nextCursor != null,
            busy: _busy || history.isLoading,
            onRefresh: () => ref.invalidate(provider),
            filters: [
              for (final (label, all) in const [
                ('This Branch', false),
                ('All Branches', true),
              ])
                ChoiceChip(
                  label: Tr(label),
                  showCheckmark: false,
                  selected: _allBranches == all,
                  onSelected: (_) => _show(allBranches: all),
                ),
            ],
          ),
          Expanded(
            child: CommitList(
              key: ValueKey(_allBranches),
              runtimeId: widget.runtimeId,
              workspaceId: widget.workspaceId,
              allBranches: _allBranches,
              wide: box.maxWidth >= _wideFrom,
              stateKey: '$_storeKey/${_allBranches ? 'all' : 'head'}',
              run: _run,
              onOpen: widget.onOpen,
            ),
          ),
        ],
      ),
    );
  }
}

/// The commits that changed one file. Choosing one opens its changes.
class const FileHistoryPane({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final String path,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<FileHistoryPane> createState() => _FileHistoryPaneState();
}

class _FileHistoryPaneState extends ConsumerState<FileHistoryPane> {
  MobileGitFileHistoryPage? _history;
  bool _busy = false;
  Object? _error;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  /// Reads the next page, or the first one again.
  Future<void> _load({bool again = false}) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    final shown = again ? null : _history;
    try {
      final client = await ref.read(
        hostConnectionProvider(widget.runtimeId).future,
      );
      final page = await client.loadWorkspaceGitFileHistory(
        widget.workspaceId,
        relativePath: widget.path,
        cursor: shown?.nextCursor,
      );
      _history = shown?.append(page) ?? page;
    } on Object catch (error) {
      _error = error;
    }
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final history = _history;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        _HistoryBar(
          title: widget.path,
          count: history?.commits.length,
          more: history?.nextCursor != null,
          busy: _busy,
          onRefresh: () => unawaited(_load(again: true)),
        ),
        if (_error case final error?)
          Padding(
            padding: const EdgeInsets.all(AleraTokens.space12),
            child: Tr(
              errorText(error),
              style: const TextStyle(color: AleraTokens.error),
            ),
          ),
        Expanded(
          child: history != null && history.commits.isEmpty
              ? AleraEmptyState(
                  message: context.tr('No commit has changed this file.'),
                )
              : ListView(
                  children: [
                    for (final entry in history?.commits ?? const [])
                      _row(entry),
                    if (history?.nextCursor != null)
                      TextButton(
                        onPressed: _busy ? null : () => unawaited(_load()),
                        child: const Tr('Load More'),
                      ),
                  ],
                ),
        ),
      ],
    );
  }

  Widget _row(MobileGitFileHistoryEntry entry) {
    final commit = entry.commit;
    final date = DateTime.fromMillisecondsSinceEpoch(commit.timestamp * 1000);
    return ListTile(
      key: ValueKey(commit.id),
      dense: true,
      title: Text(commit.summary, overflow: .ellipsis),
      subtitle: Text(
        '${commit.id.substring(0, 7)}  ${commit.author}, '
        '${dateTimeText(context, date)}',
        overflow: .ellipsis,
      ),
      onTap: () => widget.onOpen(
        .new(
          path: widget.path,
          commit: commit.id,
          baseCommit: entry.changesAgainst.first,
        ),
      ),
    );
  }
}

class const _HistoryBar({
  required final String title,
  required final int? count,

  /// Whether there are commits beyond [count].
  required final bool more,
  required final bool busy,
  required final VoidCallback onRefresh,
  final List<Widget> filters = const [],
}) extends StatelessWidget {
  // What the title keeps before the filters have to scroll.
  static const _filtersShare = 0.6;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return LayoutBuilder(
      builder: (context, box) => Container(
        height: AleraWebTokens.headerHeight,
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space12),
        decoration: const BoxDecoration(
          border: Border(bottom: BorderSide(color: AleraTokens.borderSubtle)),
        ),
        child: Row(
          spacing: AleraTokens.space8,
          children: [
            const Icon(
              LucideIcons.gitGraph,
              size: AleraTokens.space16,
              color: AleraTokens.foregroundMuted,
            ),
            Expanded(
              child: Row(
                spacing: AleraTokens.space8,
                children: [
                  Flexible(
                    child: Text(
                      title,
                      overflow: .ellipsis,
                      style: text.titleSmall,
                    ),
                  ),
                  if (count case final count?)
                    Text(
                      '$count${more ? '+' : ''}',
                      style: text.labelSmall?.copyWith(
                        color: AleraTokens.foregroundFaint,
                      ),
                    ),
                ],
              ),
            ),
            if (busy)
              const SizedBox.square(
                dimension: AleraTokens.iconSm,
                child: CircularProgressIndicator(
                  strokeWidth: AleraWebTokens.strokeThin,
                ),
              ),
            ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: box.maxWidth * _filtersShare,
              ),
              child: SingleChildScrollView(
                scrollDirection: .horizontal,
                child: Row(spacing: AleraTokens.space8, children: filters),
              ),
            ),
            IconAction(
              tooltip: 'Refresh Commits',
              icon: LucideIcons.refreshCw,
              size: AleraWebTokens.stripButtonSize,
              onPressed: busy ? null : onRefresh,
            ),
          ],
        ),
      ),
    );
  }
}
