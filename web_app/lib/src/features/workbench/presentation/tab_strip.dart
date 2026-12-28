import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_tab_chip.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The tabs of one pane as on the desktop: pinned ones stay at the left, the
/// others scroll and always keep the active one in view.
class const TabStrip({
  super.key,
  required final List<WorkbenchTab> tabs,
  required final String? active,
  required final Widget Function(WorkbenchTab tab) chip,

  /// A tab was dropped in the gap before the tab at this index, or behind the
  /// last one.
  required final void Function(WorkbenchTab tab, int gap) onDrop,

  /// Behind the last tab, or beside the strip when the tabs do not fit.
  required final Widget newTab,
  required final List<Widget> actions,

  /// Pinned before every tab.
  final Widget? leading,
}) extends StatefulWidget {
  @override
  State<TabStrip> createState() => _TabStripState();
}

class _TabStripState extends State<TabStrip> {
  static const _scrollTime = Duration(milliseconds: 140);
  static const _gap = AleraTokens.space8;

  final _scroll = ScrollController();
  final _activeTab = GlobalKey();
  bool _overflows = false;
  bool _moreLeft = false;
  bool _moreRight = false;

  /// Where a dragged tab would go.
  int? _target;

  @override
  void initState() {
    super.initState();
    _scroll.addListener(_measure);
    _reveal();
  }

  @override
  void didUpdateWidget(TabStrip old) {
    super.didUpdateWidget(old);
    if (old.active != widget.active || old.tabs.length != widget.tabs.length) {
      _reveal();
    }
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  void _measure() {
    if (!mounted || !_scroll.hasClients) return;
    final position = _scroll.position;
    final overflows = position.maxScrollExtent > 0.5;
    final left = overflows && position.pixels > 0.5;
    final right = overflows && position.extentAfter > 0.5;
    if ((overflows, left, right) == (_overflows, _moreLeft, _moreRight)) return;
    final moved = overflows != _overflows;
    setState(() {
      _overflows = overflows;
      _moreLeft = left;
      _moreRight = right;
    });
    if (moved) _reveal();
  }

  void _reveal() => WidgetsBinding.instance.addPostFrameCallback((_) {
    final tab = _activeTab.currentContext;
    if (!mounted || tab == null) return;
    for (final policy in const [
      ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
      ScrollPositionAlignmentPolicy.keepVisibleAtStart,
    ]) {
      unawaited(Scrollable.ensureVisible(tab, alignmentPolicy: policy));
    }
  });

  void _page(int direction) {
    final position = _scroll.position;
    final page = (position.viewportDimension * 0.65).clamp(120.0, 260.0);
    unawaited(
      _scroll.animateTo(
        (position.pixels + page * direction).clamp(
          0.0,
          position.maxScrollExtent,
        ),
        duration: _scrollTime,
        curve: Curves.easeOutCubic,
      ),
    );
  }

  /// Most mice have no horizontal wheel.
  void _wheel(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || event.scrollDelta.dx != 0) return;
    final position = _scroll.position;
    position.jumpTo(
      (position.pixels + event.scrollDelta.dy).clamp(
        position.minScrollExtent,
        position.maxScrollExtent,
      ),
    );
  }

  /// Null where the tab already is.
  int? _useful(WorkbenchTab moved, int gap) {
    final from = widget.tabs.indexWhere((tab) => tab.key == moved.key);
    return from >= 0 && (gap == from || gap == from + 1) ? null : gap;
  }

  void _aim(int? gap) {
    if (gap != _target) setState(() => _target = gap);
  }

  void _drop(WorkbenchTab tab, int gap) {
    _aim(null);
    if (_useful(tab, gap) case final gap?) widget.onDrop(tab, gap);
  }

  /// The gap a pointer over the tab at [index] is nearest to.
  int _gapAt(BuildContext context, int index, Offset pointer) {
    final box = context.findRenderObject()! as RenderBox;
    return box.globalToLocal(pointer).dx < (box.size.width - _gap) / 2
        ? index
        : index + 1;
  }

  Widget _tab(int index) {
    final tab = widget.tabs[index];
    Widget mark({double? left, double? right}) => Positioned(
      left: left,
      right: right,
      top: 0,
      bottom: 0,
      width: AleraTokens.space2,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: AleraTokens.accent,
          borderRadius: .circular(AleraTokens.radiusSm),
        ),
      ),
    );
    const between = (_gap - AleraTokens.space2) / 2;
    return KeyedSubtree(
      key: ValueKey(tab.key),
      child: Builder(
        builder: (context) => DragTarget<WorkbenchTab>(
          onMove: (drag) =>
              _aim(_useful(drag.data, _gapAt(context, index, drag.offset))),
          onLeave: (_) => _aim(null),
          onAcceptWithDetails: (drag) =>
              _drop(drag.data, _gapAt(context, index, drag.offset)),
          builder: (_, _, _) => Stack(
            clipBehavior: .none,
            children: [
              Padding(
                padding: const EdgeInsets.only(right: _gap),
                child: widget.chip(tab),
              ),
              if (tab.key == widget.active)
                Positioned.fill(
                  child: IgnorePointer(child: SizedBox(key: _activeTab)),
                ),
              if (index == 0 && _target == 0)
                mark(left: -between - AleraTokens.space2),
              if (_target == index + 1) mark(right: between),
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    // The room for the tabs also changes with the window and their titles.
    WidgetsBinding.instance.addPostFrameCallback((_) => _measure());
    final pinned = widget.tabs.where((tab) => tab.pinned).length;
    return DragTarget<WorkbenchTab>(
      onMove: (drag) => _aim(_useful(drag.data, widget.tabs.length)),
      onLeave: (_) => _aim(null),
      onAcceptWithDetails: (drag) => _drop(drag.data, widget.tabs.length),
      builder: (_, _, _) => Container(
        height: AleraWebTokens.headerHeight,
        color: AleraTokens.surface,
        child: Row(
          children: [
            const SizedBox(width: AleraTokens.space8),
            ?widget.leading,
            for (var index = 0; index < pinned; index++) _tab(index),
            Expanded(
              child: Listener(
                onPointerSignal: _wheel,
                child: SingleChildScrollView(
                  controller: _scroll,
                  scrollDirection: .horizontal,
                  padding: const EdgeInsets.symmetric(
                    horizontal: AleraTokens.space8,
                    vertical: AleraTokens.space6,
                  ),
                  child: Row(
                    children: [
                      for (
                        var index = pinned;
                        index < widget.tabs.length;
                        index++
                      )
                        _tab(index),
                      if (!_overflows) widget.newTab,
                    ],
                  ),
                ),
              ),
            ),
            if (_overflows) ...[
              if (!isTouchDevice)
                for (final (tooltip, icon, direction, more) in [
                  ('Scroll Tabs Left', LucideIcons.chevronLeft, -1, _moreLeft),
                  (
                    'Scroll Tabs Right',
                    LucideIcons.chevronRight,
                    1,
                    _moreRight,
                  ),
                ])
                  IconAction(
                    tooltip: tooltip,
                    icon: icon,
                    size: AleraTokens.space24,
                    iconSize: AleraWebTokens.iconMd,
                    onPressed: more ? () => _page(direction) : null,
                  ),
              widget.newTab,
            ],
            ...widget.actions,
            const SizedBox(width: AleraTokens.space4),
          ],
        ),
      ),
    );
  }
}
