import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:flutter/material.dart';

const MobileGitHistoryAnchor mobileGitHistoryTop = (
  commitId: null,
  fraction: 0.0,
  headerOffset: 0.0,
);

/// Keep the first visible commit and its fractional row offset, rather than
/// a pixel offset that would select another commit after inserts or reorders.
class MobileGitHistoryList extends StatefulWidget {
  const MobileGitHistoryList({
    super.key,
    required this.controller,
    required this.commits,
    required this.headers,
    required this.footers,
    required this.prototype,
    required this.rowBuilder,
    required this.initialAnchor,
    required this.query,
    required this.onAnchorChanged,
    required this.onNotification,
  });

  final ScrollController controller;
  final List<MobileWorkspaceGitCommit> commits;
  final List<Widget> headers;
  final List<Widget> footers;
  final Widget prototype;
  final IndexedWidgetBuilder rowBuilder;
  final MobileGitHistoryAnchor initialAnchor;
  final String query;
  final ValueChanged<MobileGitHistoryAnchor> onAnchorChanged;
  final bool Function(ScrollNotification) onNotification;

  @override
  State<MobileGitHistoryList> createState() => _MobileGitHistoryListState();
}

class _MobileGitHistoryListState extends State<MobileGitHistoryList> {
  final _header = GlobalKey();
  final _prototype = GlobalKey();
  MobileGitHistoryAnchor? _pending;
  bool _scheduled = false;
  bool _restoring = false;

  double? _height(GlobalKey key) {
    final render = key.currentContext?.findRenderObject();
    return render is RenderBox && render.attached && render.hasSize
        ? render.size.height
        : null;
  }

  MobileGitHistoryAnchor? _capture(List<MobileWorkspaceGitCommit> commits) {
    final controller = widget.controller;
    if (!controller.hasClients || !controller.position.hasContentDimensions) {
      return null;
    }
    final header = _height(_header);
    if (header == null) return null;
    final pixels = controller.offset.clamp(0.0, double.infinity);
    if (pixels < header || commits.isEmpty) {
      return (
        commitId: null,
        fraction: 0.0,
        headerOffset: pixels.clamp(0.0, header),
      );
    }
    final extent = _height(_prototype);
    if (extent == null || extent <= 0) return null;
    final position = (pixels - header) / extent;
    final index = position.floor().clamp(0, commits.length - 1);
    return (
      commitId: commits[index].id,
      fraction: (position - index).clamp(0.0, 0.999999),
      headerOffset: 0.0,
    );
  }

  @override
  void initState() {
    super.initState();
    _pending = widget.initialAnchor;
    _schedule();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _pending ??= _capture(widget.commits);
    _schedule();
  }

  @override
  void didUpdateWidget(covariant MobileGitHistoryList oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.query != widget.query) {
      _pending = mobileGitHistoryTop;
    } else {
      _pending ??= _capture(oldWidget.commits);
      final anchor = _pending;
      if (anchor != null &&
          anchor.commitId != null &&
          !identical(oldWidget.commits, widget.commits)) {
        final ids = widget.commits.map((commit) => commit.id).toSet();
        if (!ids.contains(anchor.commitId)) {
          // During a rewrite prefer the nearest surviving older row, then a
          // newer neighbor. Never fetch or display removed commits to restore.
          final old = oldWidget.commits;
          final index = old.indexWhere(
            (commit) => commit.id == anchor.commitId,
          );
          String? replacement;
          if (index >= 0) {
            for (var distance = 1; distance < old.length; distance++) {
              final after = index + distance;
              final before = index - distance;
              if (after < old.length && ids.contains(old[after].id)) {
                replacement = old[after].id;
                break;
              }
              if (before >= 0 && ids.contains(old[before].id)) {
                replacement = old[before].id;
                break;
              }
            }
          }
          _pending = replacement == null
              ? mobileGitHistoryTop
              : (
                  commitId: replacement,
                  fraction: anchor.fraction,
                  headerOffset: 0.0,
                );
        }
      }
    }
    _schedule();
  }

  void _schedule() {
    if (_scheduled) return;
    _scheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _scheduled = false;
      if (!mounted) return;
      final header = _height(_header);
      final extent = _height(_prototype);
      final anchor = _pending;
      if (!widget.controller.hasClients ||
          !widget.controller.position.hasContentDimensions ||
          header == null ||
          (widget.commits.isNotEmpty && (extent == null || extent <= 0))) {
        return;
      }
      final position = widget.controller.position;
      // The list may have changed during a drag. Do not seize the gesture.
      if (position.isScrollingNotifier.value) {
        _pending = null;
        return;
      }
      _pending = null;
      if (anchor != null) {
        final index = anchor.commitId == null
            ? -1
            : widget.commits.indexWhere(
                (commit) => commit.id == anchor.commitId,
              );
        final target = index >= 0
            ? header + (index + anchor.fraction) * extent!
            : anchor.commitId == null
            ? anchor.headerOffset.clamp(0.0, header)
            : 0.0;
        final clamped = target.clamp(
          position.minScrollExtent,
          position.maxScrollExtent,
        );
        if ((position.pixels - clamped).abs() > 0.5) {
          _restoring = true;
          try {
            widget.controller.jumpTo(clamped);
          } finally {
            _restoring = false;
          }
        }
      }
      final current = _capture(widget.commits);
      if (current != null) widget.onAnchorChanged(current);
    });
  }

  @override
  Widget build(BuildContext context) {
    // Register responsive dependencies before the prototype is measured again.
    MediaQuery.sizeOf(context);
    MediaQuery.textScalerOf(context);
    Theme.of(context);
    final indexes = <String, int>{
      for (var i = 0; i < widget.commits.length; i++) widget.commits[i].id: i,
    };
    return NotificationListener<ScrollNotification>(
      onNotification: (notification) {
        if (_restoring) return false;
        if (notification.depth == 0 && notification is ScrollEndNotification) {
          _pending = null;
          final anchor = _capture(widget.commits);
          if (anchor != null) widget.onAnchorChanged(anchor);
        }
        return widget.onNotification(notification);
      },
      child: CustomScrollView(
        controller: widget.controller,
        physics: const AlwaysScrollableScrollPhysics(),
        slivers: [
          SliverToBoxAdapter(
            child: Column(
              key: _header,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: widget.headers,
            ),
          ),
          if (widget.commits.isNotEmpty)
            SliverPrototypeExtentList(
              prototypeItem: KeyedSubtree(
                key: _prototype,
                child: widget.prototype,
              ),
              delegate: SliverChildBuilderDelegate(
                (context, index) => KeyedSubtree(
                  key: ValueKey(widget.commits[index].id),
                  child: widget.rowBuilder(context, index),
                ),
                childCount: widget.commits.length,
                findChildIndexCallback: (key) =>
                    key is ValueKey<String> ? indexes[key.value] : null,
              ),
            ),
          SliverToBoxAdapter(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: widget.footers,
            ),
          ),
        ],
      ),
    );
  }
}
