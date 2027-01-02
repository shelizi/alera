import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';

import 'management_transcript_scroll.dart';

/// The handle at the side of a chat. Its place stands for a message, not for a
/// length in pixels, which is only estimated while rows are not built.
class ManagementScrollHandle extends StatefulWidget {
  const ManagementScrollHandle({
    super.key,
    required this.scroll,
    required this.count,
    required this.leading,
    required this.touch,
    required this.top,
    required this.child,
    this.onRelease,
  });
  final ManagementTranscriptScroll scroll;

  /// All rows of the list, and how many of them come before the first one that
  /// has a key.
  final int count;
  final int leading;

  /// The room above the first row.
  final double top;

  /// For a finger: larger, and it only takes touches while it is large.
  final bool touch;

  /// Holds the scroll view.
  final Widget child;

  /// After the handle was let go.
  final VoidCallback? onRelease;

  static const height = 56.0;
  static const touchWidth = 44.0;
  static const linger = Duration(milliseconds: 1500);

  @override
  State<ManagementScrollHandle> createState() => _ManagementScrollHandleState();
}

class _ManagementScrollHandleState extends State<ManagementScrollHandle> {
  /// Null while the chat does not scroll.
  final _at = ValueNotifier<double?>(null);
  bool _large = false;
  bool _pressed = false;
  bool _pending = false;

  /// A finger is on the large handle, which must stay under it.
  bool _touched = false;
  Timer? _hide;
  Timer? _press;

  /// Taken when the drag begins, so that the range stays the same.
  ({
    List<String> keys,
    int count,
    int leading,
    double place,
    double handle,
    double from,
  })?
  _drag;
  double _place = 0;

  ManagementTranscriptScroll get _scroll => widget.scroll;

  @override
  void dispose() {
    _hide?.cancel();
    _press?.cancel();
    _at.dispose();
    super.dispose();
  }

  void _grow() {
    _hide?.cancel();
    if (!_large && mounted) setState(() => _large = true);
  }

  void _shrink() {
    _hide?.cancel();
    _hide = Timer(ManagementScrollHandle.linger, () {
      if (mounted && _drag == null && !_touched) {
        setState(() => _large = false);
      }
    });
  }

  /// After the layout, when the rows are where they are shown.
  void _follow() {
    if (_pending) return;
    _pending = true;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        _pending = false;
        if (!mounted || _drag != null) return;
        final position = _scroll.position;
        _at.value =
            position == null ||
                position.maxScrollExtent - position.minScrollExtent <= 0 ||
                widget.count == 0
            ? null
            : _scroll.showsEnd
            ? 1
            : _scroll.rowAtHandle(widget.count, widget.leading, widget.top) /
                  widget.count;
      })
      ..ensureVisualUpdate();
  }

  bool _onScroll(ScrollNotification notification) {
    if (notification.depth != 0 || notification.metrics.axis != Axis.vertical) {
      return false;
    }
    final reader =
        notification is UserScrollNotification &&
            notification.direction != ScrollDirection.idle ||
        notification is ScrollStartNotification &&
            notification.dragDetails != null;
    if (reader) _grow();
    if (notification is ScrollEndNotification && _large) _shrink();
    _follow();
    return false;
  }

  void _down() {
    _touched = true;
    _grow();
    _press?.cancel();
    // A tap on what lies below is not a hold.
    _press = Timer(const Duration(milliseconds: 150), _hold);
  }

  void _hold() {
    _press?.cancel();
    if (_pressed || !mounted) return;
    setState(() => _pressed = true);
    if (widget.touch) unawaited(HapticFeedback.selectionClick());
  }

  void _up() {
    _touched = false;
    _press?.cancel();
    if (_drag != null) return;
    if (_pressed) setState(() => _pressed = false);
    _shrink();
  }

  /// One page up or down.
  void _turn(int direction) {
    _scroll.page(direction);
    widget.onRelease?.call();
  }

  void _start(DragStartDetails details) {
    final keys = List.of(_scroll.rowKeys);
    final handle = _at.value;
    if (keys.isEmpty || widget.count == 0 || handle == null) return;
    _hold();
    _place = _scroll.rowAtHandle(widget.count, widget.leading, widget.top);
    _drag = (
      keys: keys,
      count: widget.count,
      leading: widget.leading,
      place: _place,
      handle: handle,
      from: details.globalPosition.dy,
    );
    _scroll.startDrag();
    _scroll.handle.value = handle;
  }

  void _update(DragUpdateDetails details, double track) {
    final drag = _drag;
    if (drag == null || track <= 0) return;
    final moved = (details.globalPosition.dy - drag.from) / track;
    final handle = (drag.handle + moved).clamp(0.0, 1.0);
    // Where the drag began stays where it was, and both ends are reached from
    // there. At the end, the handle is lower than its row would put it.
    final place = handle <= drag.handle
        ? drag.handle == 0
              ? drag.place
              : drag.place * handle / drag.handle
        : drag.place +
              (drag.count - drag.place) *
                  (handle - drag.handle) /
                  (1 - drag.handle);
    // A finger that holds still changes nothing.
    if ((place - _place).abs() < 1e-6) return;
    _place = place;
    _at.value = handle;
    _scroll.showRow(place, drag.keys, count: drag.count, leading: drag.leading);
    _scroll.handle.value = handle;
  }

  void _end() {
    final drag = _drag;
    _press?.cancel();
    if (drag == null) return _up();
    _drag = null;
    _touched = false;
    // A handle at the bottom may be ahead of the layout of its last place.
    _scroll.endDrag(atEnd: _at.value == 1 || _scroll.showsEnd);
    setState(() => _pressed = false);
    _shrink();
    widget.onRelease?.call();
  }

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final large = !widget.touch || _large;
    final width = widget.touch ? ManagementScrollHandle.touchWidth : 12.0;
    return NotificationListener<ScrollMetricsNotification>(
      onNotification: (notification) {
        if (notification.depth == 0) _follow();
        return false;
      },
      child: Stack(
        fit: StackFit.passthrough,
        children: [
          NotificationListener<ScrollNotification>(
            onNotification: _onScroll,
            child: widget.child,
          ),
          Positioned(
            top: 0,
            bottom: 0,
            right: 0,
            width: width,
            child: LayoutBuilder(
              builder: (context, constraints) {
                final track =
                    constraints.maxHeight - ManagementScrollHandle.height;
                return ValueListenableBuilder(
                  valueListenable: _at,
                  builder: (context, at, _) {
                    if (at == null || track <= 0) {
                      return const SizedBox.shrink();
                    }
                    final thumb = Align(
                      alignment: Alignment.centerRight,
                      child: Padding(
                        padding: const EdgeInsets.only(right: 2),
                        child: AnimatedContainer(
                          key: const Key('management-scroll-thumb'),
                          duration: const Duration(milliseconds: 120),
                          width: large ? 8 : 3,
                          height: ManagementScrollHandle.height,
                          decoration: BoxDecoration(
                            color: _pressed
                                ? colors.primary
                                : colors.onSurfaceVariant.withValues(
                                    alpha: large ? 0.7 : 0.35,
                                  ),
                            borderRadius: BorderRadius.circular(4),
                          ),
                        ),
                      ),
                    );
                    return Stack(
                      children: [
                        if (!widget.touch)
                          Positioned.fill(
                            child: GestureDetector(
                              key: const Key('management-scroll-track'),
                              behavior: HitTestBehavior.opaque,
                              onTapUp: (details) {
                                final y = details.localPosition.dy;
                                final top = at * track;
                                if (y < top) {
                                  _turn(-1);
                                } else if (y >
                                    top + ManagementScrollHandle.height) {
                                  _turn(1);
                                }
                              },
                            ),
                          ),
                        Positioned(
                          top: at * track,
                          left: 0,
                          right: 0,
                          height: ManagementScrollHandle.height,
                          // Thin, it takes nothing from what lies below.
                          child: !large
                              ? IgnorePointer(child: thumb)
                              : Listener(
                                  key: const Key('management-scroll-handle'),
                                  // What lies below still gets its taps and
                                  // its swipes to the side.
                                  behavior: HitTestBehavior.translucent,
                                  onPointerDown: (_) => _down(),
                                  onPointerUp: (_) => _up(),
                                  onPointerCancel: (_) => _up(),
                                  child: GestureDetector(
                                    behavior: HitTestBehavior.translucent,
                                    onVerticalDragStart: _start,
                                    onVerticalDragUpdate: (details) =>
                                        _update(details, track),
                                    onVerticalDragEnd: (_) => _end(),
                                    onVerticalDragCancel: _end,
                                    child: thumb,
                                  ),
                                ),
                        ),
                      ],
                    );
                  },
                );
              },
            ),
          ),
        ],
      ),
    );
  }
}
