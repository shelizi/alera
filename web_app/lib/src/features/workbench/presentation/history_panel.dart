import 'dart:async';
import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_details.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The commit graph, and the files of the commit chosen in it.
class const HistoryPanel({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<HistoryPanel> createState() => _HistoryPanelState();
}

class _HistoryPanelState extends ConsumerState<HistoryPanel>
    with AutomaticKeepAliveClientMixin {
  static const _rowHeight = 44.0;
  static const _maxLanes = 6;
  // How far from the end the next commits are requested.
  static const _loadAhead = 600.0;

  bool _allBranches = false;
  MobileWorkspaceGitCommit? _commit;
  List<MobileWorkspaceGitCommit>? _drawn;
  MobileGitGraphLayout? _graph;

  @override
  bool get wantKeepAlive => true;

  MobileGitGraphLayout _layout(List<MobileWorkspaceGitCommit> commits) {
    if (!identical(commits, _drawn)) {
      _drawn = commits;
      _graph = (MobileGitGraphBuilder()..append(commits)).snapshot();
    }
    return _graph!;
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final provider = workspaceHistoryProvider(
      widget.runtimeId,
      widget.workspaceId,
      allBranches: _allBranches,
    );
    final history = ref.watch(provider);
    if (_commit case final commit?) {
      return CommitDetails(
        runtimeId: widget.runtimeId,
        workspaceId: widget.workspaceId,
        commit: commit,
        onBack: () => setState(() => _commit = null),
        onOpen: widget.onOpen,
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const EdgeInsets.all(AleraTokens.space8),
          child: Row(
            spacing: AleraTokens.space8,
            children: [
              for (final (label, all) in [
                ('This Branch', false),
                ('All Branches', true),
              ])
                ChoiceChip(
                  label: Text(label),
                  showCheckmark: false,
                  selected: _allBranches == all,
                  onSelected: (_) => setState(() => _allBranches = all),
                ),
              const Spacer(),
              IconButton(
                tooltip: 'Refresh History',
                visualDensity: .compact,
                onPressed: () => ref.invalidate(provider),
                icon: const Icon(
                  LucideIcons.refreshCw,
                  size: AleraTokens.space16,
                ),
              ),
            ],
          ),
        ),
        SizedBox(
          height: 1,
          child: history.isLoading && history.hasValue
              ? const LinearProgressIndicator()
              : const Divider(),
        ),
        Expanded(
          child: switch (history) {
            AsyncValue(isLoading: false, error: final error?) =>
              AleraEmptyState(message: '$error'),
            AsyncValue(value: final value?) when value.commits.isEmpty =>
              const AleraEmptyState(message: 'No commits yet.'),
            AsyncValue(value: final value?) => _list(value, provider),
            _ => const Center(child: CircularProgressIndicator()),
          },
        ),
      ],
    );
  }

  Widget _list(
    MobileWorkspaceGitHistory history,
    WorkspaceHistoryProvider provider,
  ) {
    final commits = history.commits;
    final graph = _layout(commits);
    final refs = <String, List<MobileWorkspaceGitRef>>{};
    for (final ref in history.refs) {
      refs.putIfAbsent(ref.commitId, () => []).add(ref);
    }
    return NotificationListener<ScrollMetricsNotification>(
      onNotification: (event) => _near(event.metrics, provider),
      child: NotificationListener<ScrollUpdateNotification>(
        onNotification: (event) => _near(event.metrics, provider),
        child: ListView.builder(
          // Coming back from a commit returns to the same place.
          key: PageStorageKey(('history', _allBranches)),
          itemExtent: _rowHeight,
          itemCount: commits.length,
          itemBuilder: (context, index) => _row(
            commits[index],
            refs[commits[index].id] ?? const [],
            graph.valid && index < graph.rows.length ? graph.rows[index] : null,
            math.min(graph.laneCount, _maxLanes),
          ),
        ),
      ),
    );
  }

  bool _near(ScrollMetrics metrics, WorkspaceHistoryProvider provider) {
    if (metrics.extentAfter < _loadAhead) {
      unawaited(ref.read(provider.notifier).loadMore());
    }
    return false;
  }

  Widget _row(
    MobileWorkspaceGitCommit commit,
    List<MobileWorkspaceGitRef> refs,
    MobileGitGraphRow? graph,
    int lanes,
  ) {
    final text = Theme.of(context).textTheme;
    final muted = text.labelSmall?.copyWith(color: AleraTokens.foregroundMuted);
    return InkWell(
      key: ValueKey(commit.id),
      onTap: () => setState(() => _commit = commit),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
        child: Row(
          spacing: AleraTokens.space8,
          children: [
            if (graph != null)
              SizedBox(
                width: MobileGitGraphGutter.laneWidth * lanes,
                height: _rowHeight,
                child: MobileGitGraphGutter(
                  row: graph,
                  firstLane: 0,
                  visibleLanes: lanes,
                ),
              ),
            Expanded(
              child: Column(
                mainAxisAlignment: .center,
                crossAxisAlignment: .start,
                children: [
                  Text(
                    commit.summary,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: text.bodySmall,
                  ),
                  Text.rich(
                    TextSpan(
                      children: [
                        for (final ref in refs)
                          TextSpan(
                            text: '${ref.name}  ',
                            style: TextStyle(
                              color: ref.remote
                                  ? AleraTokens.foregroundMuted
                                  : AleraTokens.foreground,
                              fontWeight: .bold,
                            ),
                          ),
                        TextSpan(
                          text:
                              '${commit.id.substring(0, 7)}  '
                              '${commit.author}',
                        ),
                      ],
                    ),
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: muted,
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
