import 'dart:async';
import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/change_list.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_menu.dart';
import 'package:alera_web/src/features/workbench/presentation/file_icon.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Commits with their graph. A click shows the files of one below it.
class const CommitList({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final bool allBranches,
  required final ValueChanged<WorkbenchDocument> onOpen,

  /// Runs a change to the repository and reads everything again.
  required final Future<void> Function(Future<String?> Function() change) run,

  /// Whether the author and the date fit beside the subject.
  final bool wide = false,

  /// Under what name to remember the opened commit and the scroll position.
  final String? stateKey,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<CommitList> createState() => _CommitListState();
}

class _CommitListState extends ConsumerState<CommitList> {
  static const _rowHeight = 28.0;
  static const _maxLanes = 6;
  // How far from the end the next commits are requested.
  static const _loadAhead = 600.0;

  late final _store = ref.read(pageStateStoreProvider);
  late String? _open = switch (widget.stateKey) {
    final key? => _store.restore(key, (value) => value as String),
    null => null,
  };
  List<MobileWorkspaceGitCommit>? _drawn;
  MobileGitGraphLayout? _graph;

  WorkspaceHistoryProvider get _provider => workspaceHistoryProvider(
    widget.runtimeId,
    widget.workspaceId,
    allBranches: widget.allBranches,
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

  void _toggle(String commit) {
    setState(() => _open = _open == commit ? null : commit);
    if (widget.stateKey case final key?) _store.write(key, _open);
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
    _ => const Center(child: CircularProgressIndicator()),
  };

  Widget _list(MobileWorkspaceGitHistory history) {
    final commits = history.commits;
    final graph = _layout(commits);
    final refs = <String, List<MobileWorkspaceGitRef>>{};
    for (final ref in history.refs) {
      refs.putIfAbsent(ref.commitId, () => []).add(ref);
    }
    final lanes = math.min(graph.laneCount, _maxLanes);
    return NotificationListener<ScrollMetricsNotification>(
      onNotification: (event) => _near(event.metrics),
      child: NotificationListener<ScrollUpdateNotification>(
        onNotification: (event) => _near(event.metrics),
        child: ListView.builder(
          key: widget.stateKey == null
              ? null
              : PageStorageKey(widget.stateKey!),
          itemCount: commits.length,
          itemBuilder: (context, index) {
            final commit = commits[index];
            final open = commit.id == _open;
            return Column(
              crossAxisAlignment: .stretch,
              children: [
                _row(
                  commit,
                  refs[commit.id] ?? const [],
                  graph.valid && index < graph.rows.length
                      ? graph.rows[index]
                      : null,
                  lanes,
                  open: open,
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

  Widget _row(
    MobileWorkspaceGitCommit commit,
    List<MobileWorkspaceGitRef> refs,
    MobileGitGraphRow? graph,
    int lanes, {
    required bool open,
  }) {
    final text = Theme.of(context).textTheme;
    final muted = text.labelSmall?.copyWith(color: AleraTokens.foregroundMuted);
    return InkWell(
      key: ValueKey(commit.id),
      onTap: () => _toggle(commit.id),
      onLongPress: () {
        final box = context.findRenderObject()! as RenderBox;
        _menu(commit, box.localToGlobal(.zero));
      },
      onSecondaryTapDown: (tap) => _menu(commit, tap.globalPosition),
      child: Container(
        height: _rowHeight,
        color: open ? AleraTokens.accentSubtle : null,
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
        child: Row(
          spacing: AleraTokens.space6,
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
            Icon(
              open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
              size: AleraTokens.iconSm,
              color: AleraTokens.foregroundFaint,
            ),
            for (final ref in refs.take(widget.wide ? 4 : 2)) _ref(ref, muted),
            Expanded(
              child: Tooltip(
                message:
                    '${commit.summary}\n${commit.author}, '
                    '${commit.id.substring(0, 7)}',
                child: Text(
                  commit.summary,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: text.bodySmall,
                ),
              ),
            ),
            if (widget.wide) ...[
              Text(commit.author, style: muted),
              Text(_time(context, commit), style: muted),
              Text(commit.id.substring(0, 7), style: AleraTokens.monoStyle),
            ],
          ],
        ),
      ),
    );
  }

  Widget _ref(MobileWorkspaceGitRef ref, TextStyle? style) => Container(
    constraints: const BoxConstraints(
      maxWidth: AleraTokens.tabTitleMaxWidthTerminal,
    ),
    padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space4),
    decoration: BoxDecoration(
      color: AleraTokens.surfaceElevated,
      borderRadius: .circular(AleraTokens.radiusSm),
      border: Border.all(
        color: ref.remote ? AleraTokens.border : AleraTokens.foregroundFaint,
      ),
    ),
    child: Tooltip(
      message: ref.name,
      child: Text(ref.name, maxLines: 1, overflow: .ellipsis, style: style),
    ),
  );
}

String _time(BuildContext context, MobileWorkspaceGitCommit commit) =>
    dateTimeText(context, .fromMillisecondsSinceEpoch(commit.timestamp * 1000));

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
            '${commit.author}, ${_time(context, commit)}, '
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
