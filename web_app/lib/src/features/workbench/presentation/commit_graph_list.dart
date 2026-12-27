import 'dart:async';
import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

/// The commits of the graph tab. It starts at the commit that is checked out.
class const CommitGraphList({
  super.key,
  required final List<MobileWorkspaceGitCommit> commits,
  required final Map<String, List<MobileWorkspaceGitRef>> refs,

  /// The commit that is checked out, if known.
  required final String? head,

  /// Whether to look for [head] when the list is shown for the first time.
  required final bool showHead,

  /// Whether [onMore] can add commits at the end.
  required final bool more,
  required final Future<void> Function() onMore,
  required final ValueChanged<MobileWorkspaceGitCommit> onOpen,
  required final void Function(MobileWorkspaceGitCommit commit, Offset position)
  onMenu,
  required final bool wide,

  /// Under what name to remember the scroll position.
  required final String storageKey,
}) extends StatefulWidget {
  @override
  State<CommitGraphList> createState() => _CommitGraphListState();
}

class _CommitGraphListState extends State<CommitGraphList> {
  // How far from the end the next commits are requested.
  static const _loadAhead = 600.0;

  final _scroll = ScrollController();
  late MobileGitGraphLayout _graph = _layout();
  bool _looking = false;

  MobileGitGraphLayout _layout() =>
      (MobileGitGraphBuilder()..append(widget.commits)).snapshot();

  /// Remembered beside the scroll position, which wins once there is one.
  Object get _shownKey => ValueKey('${widget.storageKey}/head');

  @override
  void initState() {
    super.initState();
    final storage = PageStorage.of(context);
    if (widget.showHead &&
        storage.readState(context, identifier: _shownKey) == null) {
      storage.writeState(context, true, identifier: _shownKey);
      _looking = true;
      _look();
    }
  }

  @override
  void didUpdateWidget(CommitGraphList old) {
    super.didUpdateWidget(old);
    if (!identical(old.commits, widget.commits)) _graph = _layout();
    if (_looking) _look();
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  void _look() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (!mounted || !_looking || !_scroll.hasClients) return;
    final CommitGraphList(:commits, :head) = widget;
    final index = head == null
        ? -1
        : commits.indexWhere((commit) => commit.id == head);
    if (index < 0) {
      // More commits, or the name of this one, bring this back here.
      if (widget.more) {
        unawaited(widget.onMore());
      } else if (head != null) {
        _looking = false;
      }
      return;
    }
    final position = _scroll.position;
    final centered =
        index * CommitRow.height -
        (position.viewportDimension - CommitRow.height) / 2;
    final end = position.maxScrollExtent;
    if (centered > end && position.pixels < end) {
      // Commits added below the visible ones count only after the next layout.
      _scroll.jumpTo(end);
      return _look();
    }
    _looking = false;
    _scroll.jumpTo(centered.clamp(0, end).toDouble());
  });

  bool _near(ScrollMetrics metrics) {
    if (metrics.extentAfter < _loadAhead) unawaited(widget.onMore());
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final commits = widget.commits;
    final lanes = math.min(_graph.laneCount, CommitRow.maxLanes);
    return NotificationListener<UserScrollNotification>(
      onNotification: (event) {
        if (event.direction != ScrollDirection.idle) _looking = false;
        return false;
      },
      child: NotificationListener<ScrollMetricsNotification>(
        onNotification: (event) => _near(event.metrics),
        child: NotificationListener<ScrollUpdateNotification>(
          onNotification: (event) => _near(event.metrics),
          child: ListView.builder(
            key: PageStorageKey(widget.storageKey),
            controller: _scroll,
            itemExtent: CommitRow.height,
            itemCount: commits.length,
            itemBuilder: (context, index) {
              final commit = commits[index];
              return CommitRow(
                key: ValueKey(commit.id),
                commit: commit,
                refs: widget.refs[commit.id] ?? const [],
                graph: _graph.valid && index < _graph.rows.length
                    ? _graph.rows[index]
                    : null,
                lanes: lanes,
                head: commit.id == widget.head,
                wide: widget.wide,
                onTap: () => widget.onOpen(commit),
                onMenu: (position) => widget.onMenu(commit, position),
              );
            },
          ),
        ),
      ),
    );
  }
}
