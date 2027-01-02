import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';

import 'management_localizations.dart';
import 'management_scroll_handle.dart';
import 'management_transcript_scroll.dart';

/// What the label beside the scrollbar says about a row.
typedef ManagementRowStamp = ({DateTime? at, String? task, String? project});

/// Today the time, yesterday with that word, and the date before that.
String managementStampTime(BuildContext context, DateTime at, {DateTime? now}) {
  final local = MaterialLocalizations.of(context);
  final then = at.toLocal();
  final today = (now ?? DateTime.now()).toLocal();
  final time = local.formatTimeOfDay(
    TimeOfDay.fromDateTime(then),
    alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
  );
  if (DateUtils.isSameDay(then, today)) return time;
  if (DateUtils.isSameDay(
    then,
    DateTime(today.year, today.month, today.day - 1),
  )) {
    return managementText(context, 'Yesterday {time}', {'time': time});
  }
  final date = then.year == today.year
      ? local.formatShortMonthDay(then)
      : local.formatShortDate(then);
  return '$date $time';
}

/// Says beside the scrollbar when the uppermost message was written, while the
/// reader scrolls or holds the thumb. A jump of the app shows nothing. Only the
/// label is drawn again, never [child].
class ManagementScrollTime extends StatefulWidget {
  const ManagementScrollTime({
    super.key,
    required this.scroll,
    required this.stampOf,
    required this.child,
    this.right = 14,
  });
  final ManagementTranscriptScroll scroll;

  /// By the key of a row. Null for a row without a message, which the next one
  /// stands in for. A message without a time shows nothing.
  final ManagementRowStamp? Function(String row)? stampOf;

  /// Room for the scrollbar and what stands beside it.
  final double right;

  /// Holds the scroll view.
  final Widget child;

  static const linger = Duration(seconds: 1);

  /// Narrower than this there is only room for the time.
  static const taskMinWidth = 480.0;

  @override
  State<ManagementScrollTime> createState() => _ManagementScrollTimeState();
}

typedef _Shown = ({
  ManagementRowStamp stamp,
  double at,
  double thumb,
  bool held,
});

class _ManagementScrollTimeState extends State<ManagementScrollTime> {
  final _shown = ValueNotifier<_Shown?>(null);
  final _visible = ValueNotifier(false);
  Timer? _timer;
  bool _reader = false;
  bool _pending = false;
  ScrollMetrics? _metrics;

  @override
  void initState() {
    super.initState();
    widget.scroll.handle.addListener(_held);
  }

  @override
  void didUpdateWidget(ManagementScrollTime old) {
    super.didUpdateWidget(old);
    if (old.scroll == widget.scroll) return;
    old.scroll.handle.removeListener(_held);
    widget.scroll.handle.addListener(_held);
    _hide();
  }

  /// Beside the handle, once the rows it chose are laid out.
  void _held() {
    _timer?.cancel();
    if (widget.scroll.handle.value == null) {
      _timer = Timer(ManagementScrollTime.linger, () {
        _visible.value = false;
      });
      return;
    }
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        final at = mounted ? widget.scroll.handle.value : null;
        if (at == null) return;
        final stamp = widget.scroll.rowsInView
            .map((row) => widget.stampOf?.call(row))
            .nonNulls
            .firstOrNull;
        if (stamp == null || stamp.at == null) {
          _visible.value = false;
          return;
        }
        _shown.value = (
          stamp: stamp,
          at: at,
          thumb: ManagementScrollHandle.height,
          held: true,
        );
        _visible.value = true;
      })
      ..ensureVisualUpdate();
  }

  @override
  void dispose() {
    widget.scroll.handle.removeListener(_held);
    _timer?.cancel();
    _shown.dispose();
    _visible.dispose();
    super.dispose();
  }

  void _hide() {
    _timer?.cancel();
    _reader = false;
    _metrics = null;
    if (!_visible.value) return;
    // The viewport reports a jump of its own while it lays out, and nothing may
    // ask for another build then.
    if (SchedulerBinding.instance.schedulerPhase != .persistentCallbacks) {
      _visible.value = false;
      return;
    }
    SchedulerBinding.instance.addPostFrameCallback((_) {
      if (mounted && _metrics == null) _visible.value = false;
    });
  }

  bool _onScroll(ScrollNotification notification) {
    if (widget.stampOf == null ||
        widget.scroll.dragging ||
        notification.depth != 0 ||
        notification.metrics.axis != Axis.vertical) {
      return false;
    }
    switch (notification) {
      case UserScrollNotification(:final direction):
        if (direction != ScrollDirection.idle) _reader = true;
      case ScrollStartNotification(:final dragDetails):
        if (dragDetails != null) _reader = true;
        if (_reader) {
          _show(notification.metrics);
        } else {
          _hide();
        }
      case ScrollUpdateNotification() when _reader:
        _show(notification.metrics);
      case ScrollEndNotification() when _reader:
        _reader = false;
        _timer?.cancel();
        _timer = Timer(ManagementScrollTime.linger, () {
          _metrics = null;
          _visible.value = false;
        });
    }
    return false;
  }

  /// After the layout, when the rows are where they are shown.
  void _show(ScrollMetrics metrics) {
    _timer?.cancel();
    _metrics = metrics;
    if (_pending) return;
    _pending = true;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        _pending = false;
        if (mounted) _place();
      })
      ..ensureVisualUpdate();
  }

  void _place() {
    final metrics = _metrics;
    if (metrics == null || widget.scroll.dragging) return;
    final stamp = widget.scroll.rowsInView
        .map((row) => widget.stampOf?.call(row))
        .nonNulls
        .firstOrNull;
    if (stamp == null || stamp.at == null) {
      _visible.value = false;
      return;
    }
    final view = metrics.viewportDimension;
    final range = metrics.maxScrollExtent - metrics.minScrollExtent;
    final at = range <= 0
        ? 1.0
        : ((metrics.pixels - metrics.minScrollExtent) / range).clamp(0.0, 1.0);
    final thumb = (view * view / (view + range)).clamp(48.0, view);
    _shown.value = (stamp: stamp, at: at, thumb: thumb, held: false);
    _visible.value = true;
  }

  @override
  Widget build(BuildContext context) => Stack(
    fit: StackFit.passthrough,
    children: [
      NotificationListener<ScrollNotification>(
        onNotification: _onScroll,
        child: widget.child,
      ),
      Positioned.fill(
        child: IgnorePointer(
          child: LayoutBuilder(
            builder: (context, constraints) => ValueListenableBuilder(
              valueListenable: _visible,
              builder: (context, visible, _) => AnimatedOpacity(
                opacity: visible ? 1 : 0,
                duration: const Duration(milliseconds: 150),
                child: ValueListenableBuilder(
                  valueListenable: _shown,
                  builder: (context, shown, _) => shown == null
                      ? const SizedBox.shrink()
                      : CustomSingleChildLayout(
                          delegate: _BesideThumb(
                            shown.at,
                            shown.thumb,
                            // Clear of the finger that holds the handle.
                            shown.held
                                ? ManagementScrollHandle.touchWidth + 8
                                : widget.right,
                          ),
                          child: _Label(
                            stamp: shown.stamp,
                            width: constraints.maxWidth,
                          ),
                        ),
                ),
              ),
            ),
          ),
        ),
      ),
    ],
  );
}

class _BesideThumb extends SingleChildLayoutDelegate {
  const _BesideThumb(this.at, this.thumb, this.right);
  final double at;
  final double thumb;
  final double right;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) =>
      constraints.loosen();

  @override
  Offset getPositionForChild(Size size, Size child) {
    final center = thumb / 2 + at * (size.height - thumb);
    final most = size.height - child.height;
    return Offset(
      size.width - child.width - right,
      (center - child.height / 2).clamp(0, most < 0 ? 0 : most),
    );
  }

  @override
  bool shouldRelayout(_BesideThumb old) =>
      at != old.at || thumb != old.thumb || right != old.right;
}

class _Label extends StatelessWidget {
  const _Label({required this.stamp, required this.width});
  final ManagementRowStamp stamp;

  /// Of the chat.
  final double width;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final style = theme.textTheme.labelSmall?.copyWith(color: colors.onSurface);
    final task = width < ManagementScrollTime.taskMinWidth ? null : stamp.task;
    return DecoratedBox(
      key: const Key('management-scroll-time'),
      decoration: BoxDecoration(
        color: colors.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(6),
        border: Border.all(color: colors.outline),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
        child: ConstrainedBox(
          constraints: BoxConstraints(maxWidth: (width * 0.4).clamp(0, 320)),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Text(
                managementStampTime(context, stamp.at!),
                maxLines: 1,
                style: style,
              ),
              if (task != null) _task(context, task, style),
            ],
          ),
        ),
      ),
    );
  }

  /// The project is named only where both fit on the line.
  Widget _task(BuildContext context, String task, TextStyle? style) {
    final muted = style?.copyWith(
      color: Theme.of(context).colorScheme.onSurfaceVariant,
    );
    return LayoutBuilder(
      builder: (context, constraints) {
        var line = task;
        if (stamp.project case final project?) {
          final both = '$task · $project';
          final painter = TextPainter(
            text: TextSpan(text: both, style: muted),
            textDirection: Directionality.of(context),
            textScaler: MediaQuery.textScalerOf(context),
            maxLines: 1,
          )..layout();
          if (painter.width <= constraints.maxWidth) line = both;
          painter.dispose();
        }
        return Text(
          line,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: muted,
        );
      },
    );
  }
}
