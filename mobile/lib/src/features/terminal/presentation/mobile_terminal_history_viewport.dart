import 'dart:math' as math;

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:flutter/material.dart';

import '../domain/mobile_terminal_history_projection.dart';
import 'mobile_terminal_history_window.dart';

/// Virtualized, read-only scrollback viewport. Its row count is known before
/// fetching earlier pages, so a page arrival never moves the reading anchor.
/// The owning terminal supplies its row renderer and recording lifetime.
class MobileTerminalHistoryViewport extends StatefulWidget {
  const MobileTerminalHistoryViewport({
    super.key,
    required this.window,
    required this.rowHeight,
    required this.rowBuilder,
    this.controller,
  }) : assert(rowHeight > 0 && rowHeight < double.infinity);

  final MobileTerminalHistoryWindow window;
  final double rowHeight;
  final Widget Function(BuildContext, MobileTerminalHistoryRow) rowBuilder;
  final ScrollController? controller;

  @override
  State<MobileTerminalHistoryViewport> createState() =>
      _MobileTerminalHistoryViewportState();
}

class _MobileTerminalHistoryViewportState
    extends State<MobileTerminalHistoryViewport> {
  late ScrollController _scroll;
  bool _scheduled = false;

  @override
  void initState() {
    super.initState();
    _attach();
  }

  void _attach() {
    _scroll = widget.controller ?? ScrollController(keepScrollOffset: false);
    _scroll.addListener(_schedule);
    widget.window.addListener(_onPage);
    _schedule();
  }

  void _onPage() {
    if (!mounted) return;
    setState(() {});
    // A fast fling may have moved while both request slots were occupied.
    _schedule();
  }

  void _schedule() {
    if (_scheduled || !mounted) return;
    _scheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _scheduled = false;
      if (!mounted || _scroll.positions.length != 1) return;
      final p = _scroll.position;
      if (!p.hasContentDimensions || widget.window.totalRows == 0) return;
      final tail = widget.window.totalRows - 1;
      final last =
          tail - math.max(0, (p.pixels / widget.rowHeight).floor()).toInt();
      final first =
          tail - ((p.pixels + p.viewportDimension) / widget.rowHeight).ceil();
      widget.window.ensureViewport(first, last);
    });
  }

  @override
  void didUpdateWidget(MobileTerminalHistoryViewport oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller ||
        oldWidget.window != widget.window) {
      _scroll.removeListener(_schedule);
      oldWidget.window.removeListener(_onPage);
      if (oldWidget.controller == null) _scroll.dispose();
      _attach();
    }
    _schedule();
  }

  @override
  void dispose() {
    widget.window.removeListener(_onPage);
    _scroll.removeListener(_schedule);
    if (widget.controller == null) _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      NotificationListener<ScrollMetricsNotification>(
        onNotification: (_) {
          _schedule();
          return false;
        },
        child: ListView.builder(
          controller: _scroll,
          reverse: true,
          padding: EdgeInsets.zero,
          itemExtent: widget.rowHeight,
          itemCount: widget.window.totalRows,
          itemBuilder: (context, offset) {
            final index = widget.window.totalRows - 1 - offset;
            final row = widget.window.rowAt(index);
            if (row != null) {
              return KeyedSubtree(
                key: ValueKey(index),
                child: widget.rowBuilder(context, row),
              );
            }
            if (widget.window.failedAt(index)) {
              return GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () => widget.window.retryAt(index),
                child: const MobileText('Tap to retry history', maxLines: 1),
              );
            }
            return const SizedBox.shrink();
          },
        ),
      );
}
