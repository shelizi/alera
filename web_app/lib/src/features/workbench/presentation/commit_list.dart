import 'dart:async';
import 'dart:math' as math;

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/domain/graph_options.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/change_list.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_menu.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_row.dart';
import 'package:alera_web/src/features/workbench/presentation/file_icon.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Commits with their graph. A click shows the files of one below it.
class const CommitList({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final ValueChanged<WorkbenchDocument> onOpen,

  /// Runs a change to the repository and reads everything again.
  required final Future<void> Function(Future<String?> Function() change) run,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<CommitList> createState() => _CommitListState();
}

class _CommitListState extends ConsumerState<CommitList> {
  // How far from the end the next commits are requested.
  static const _loadAhead = 600.0;

  String? _open;
  List<MobileWorkspaceGitCommit>? _drawn;
  MobileGitGraphLayout? _graph;

  WorkspaceHistoryProvider get _provider => workspaceHistoryProvider(
    widget.runtimeId,
    widget.workspaceId,
    view: headHistory,
  );

  MobileGitGraphLayout _layout(List<MobileWorkspaceGitCommit> commits) {
    if (!identical(commits, _drawn)) {
      _drawn = commits;
      _graph = (MobileGitGraphBuilder()..append(commits)).snapshot();
    }
    return _graph!;
  }

  void _menu(MobileWorkspaceGitCommit commit, Offset position) {
    final client = ref.read(hostConnectionProvider(widget.runtimeId)).value;
    if (client == null) return;
    CommitMenu(
      context: context,
      git: .new(client: client, workspaceId: widget.workspaceId),
      run: widget.run,
    ).show(commit, position);
  }

  bool _near(ScrollMetrics metrics) {
    if (metrics.extentAfter < _loadAhead) {
      unawaited(ref.read(_provider.notifier).loadMore());
    }
    return false;
  }

  @override
  Widget build(BuildContext context) => switch (ref.watch(_provider)) {
    AsyncValue(isLoading: false, error: final error?) => SingleChildScrollView(
      padding: const EdgeInsets.all(AleraTokens.space12),
      child: Tr(errorText(error)),
    ),
    AsyncValue(value: final value?) when value.commits.isEmpty => const Padding(
      padding: EdgeInsets.all(AleraTokens.space12),
      child: Tr('No commits yet.'),
    ),
    AsyncValue(value: final value?) => _list(value),
    _ => const Center(child: ManagementSpinner.indeterminate()),
  };

  Widget _list(MobileWorkspaceGitHistory history) {
    final commits = history.commits;
    final graph = _layout(commits);
    final refs = refsByCommit(history.refs);
    final lanes = math.min(graph.laneCount, CommitRow.maxLanes);
    return NotificationListener<ScrollMetricsNotification>(
      onNotification: (event) => _near(event.metrics),
      child: NotificationListener<ScrollUpdateNotification>(
        onNotification: (event) => _near(event.metrics),
        child: ListView.builder(
          itemCount: commits.length,
          itemBuilder: (context, index) {
            final commit = commits[index];
            final open = commit.id == _open;
            return Column(
              crossAxisAlignment: .stretch,
              children: [
                CommitRow(
                  key: ValueKey(commit.id),
                  commit: commit,
                  refs: refs[commit.id] ?? const [],
                  graph: graph.valid && index < graph.rows.length
                      ? graph.rows[index]
                      : null,
                  lanes: lanes,
                  open: open,
                  onTap: () => setState(() => _open = open ? null : commit.id),
                  onMenu: (position) => _menu(commit, position),
                ),
                if (open)
                  _CommitFiles(
                    runtimeId: widget.runtimeId,
                    workspaceId: widget.workspaceId,
                    commit: commit,
                    onOpen: widget.onOpen,
                  ),
              ],
            );
          },
        ),
      ),
    );
  }
}

/// Message and changed files of one commit.
class const _CommitFiles({
  required final String runtimeId,
  required final String workspaceId,
  required final MobileWorkspaceGitCommit commit,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerWidget {
  static const _maxFiles = 200;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final base = commit.parents.firstOrNull;
    final files = ref.watch(
      commitFilesProvider(
        runtimeId,
        workspaceId,
        commit: commit.id,
        baseCommit: base,
      ),
    );
    final text = Theme.of(context).textTheme;
    final muted = text.labelSmall?.copyWith(color: AleraTokens.foregroundMuted);
    final body = commit.message.trim();
    Widget padded(Widget child) => Padding(
      padding: const EdgeInsets.fromLTRB(
        AleraTokens.space24,
        AleraTokens.space4,
        AleraTokens.space12,
        AleraTokens.space4,
      ),
      child: child,
    );
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        padded(
          Text(
            '${commit.author}, ${commitTime(context, commit)}, '
            '${commit.id.substring(0, 7)}',
            style: muted,
          ),
        ),
        if (body.contains('\n'))
          padded(SelectableText(body, style: text.bodySmall)),
        if (commit.parents.length > 1)
          padded(
            Tr('Merge commit. Compared with its first parent.', style: muted),
          ),
        ...switch (files) {
          AsyncValue(isLoading: false, error: final error?) => [
            padded(Tr(errorText(error))),
          ],
          AsyncValue(value: final value?) => [
            for (final file in value.items.take(_maxFiles)) _file(file, base),
            if (value.items.isEmpty)
              padded(Tr('No files were changed.', style: muted)),
            if (value.truncated || value.items.length > _maxFiles)
              padded(
                Tr('Only the first changed files are shown.', style: muted),
              ),
          ],
          _ => const [LinearProgressIndicator()],
        },
        const SizedBox(height: AleraTokens.space4),
      ],
    );
  }

  Widget _file(MobileWorkspaceGitChangedFile file, String? base) {
    final path = file.relativePath;
    final moved = file.oldPath != null && file.oldPath != path;
    return Tooltip(
      message: moved ? '${file.oldPath} -> $path' : path,
      child: InkWell(
        key: ValueKey(path),
        onTap: () =>
            onOpen(.new(path: path, commit: commit.id, baseCommit: base)),
        child: Container(
          height: AleraTokens.space24,
          padding: const EdgeInsets.only(
            left: AleraTokens.space24,
            right: AleraTokens.space8,
          ),
          child: Row(
            spacing: AleraTokens.space6,
            children: [
              FileIcon(path: path, size: AleraWebTokens.iconMd),
              Expanded(
                child: Text(
                  path,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: const TextStyle(fontSize: 12),
                ),
              ),
              ChangeStatus(file.status),
            ],
          ),
        ),
      ),
    );
  }
}
