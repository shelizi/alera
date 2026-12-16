import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:flutter/material.dart';

typedef WorkspaceSearchResultViewerBuilder = Widget Function(
  MobileWorkspaceContentHit hit,
  int index,
  Widget Function(bool enabled) navigation,
  bool loadingMore,
);

/// A single viewer route, not a stack of file routes. The hits view belongs
/// to one search generation and can grow as that generation loads pages.
class WorkspaceSearchResultBrowser extends StatefulWidget {
  const WorkspaceSearchResultBrowser({
    super.key,
    required this.hits,
    required this.initialIndex,
    required this.canLoadMore,
    required this.loadMore,
    required this.onSelected,
    required this.viewer,
  });

  final List<MobileWorkspaceContentHit> hits;
  final int initialIndex;
  final bool Function() canLoadMore;
  final Future<void> Function() loadMore;
  final ValueChanged<int> onSelected;
  final WorkspaceSearchResultViewerBuilder viewer;

  @override
  State<WorkspaceSearchResultBrowser> createState() =>
      _WorkspaceSearchResultBrowserState();
}

class _WorkspaceSearchResultBrowserState
    extends State<WorkspaceSearchResultBrowser> {
  late int _index = widget.initialIndex;
  bool _loading = false;

  void _select(int index) {
    if (!mounted || index < 0 || index >= widget.hits.length) return;
    setState(() => _index = index);
    widget.onSelected(index);
  }

  Future<void> _next() async {
    if (_loading) return;
    final target = _index + 1;
    if (target < widget.hits.length) {
      _select(target);
      return;
    }
    if (!widget.canLoadMore()) return;
    setState(() => _loading = true);
    try {
      await widget.loadMore();
      if (!mounted || ModalRoute.of(context)?.isCurrent != true) return;
      if (target < widget.hits.length) {
        _select(target);
      } else if (widget.canLoadMore()) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('No new results yet. Try Next again.'),
          ),
        );
      }
    } on Object {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'Next search page unavailable. Retry or return to results.',
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Widget _navigation(bool enabled) {
    final active = enabled && !_loading;
    return SafeArea(
      top: false,
      child: Material(
        color: Theme.of(context).colorScheme.surfaceContainerLow,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (_loading) const LinearProgressIndicator(minHeight: 2),
            Row(
              children: [
                IconButton(
                  tooltip: mobileText(context, 'Previous search result'),
                  icon: const Icon(Icons.keyboard_arrow_up),
                  onPressed: active && _index > 0
                      ? () => _select(_index - 1)
                      : null,
                ),
                Expanded(
                  child: Text(
                    mobileText(context, 'Match {index} / {total} loaded', {
                      'index': _index + 1,
                      'total': widget.hits.length,
                    }),
                    key: const ValueKey('file-search-result-position'),
                    textAlign: TextAlign.center,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                IconButton(
                  tooltip: mobileText(context, 'Next search result'),
                  icon: const Icon(Icons.keyboard_arrow_down),
                  onPressed:
                      active &&
                          (_index + 1 < widget.hits.length ||
                              widget.canLoadMore())
                      ? _next
                      : null,
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) =>
      widget.viewer(widget.hits[_index], _index, _navigation, _loading);
}
