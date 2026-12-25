import 'package:alera_mobile/remote_client.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

/// A row of tabs that keeps the selected one in view. The mouse wheel scrolls
/// it sideways, since most mice have no horizontal wheel.
class const TabStrip({
  super.key,
  required final Object? selected,
  required final List<(Object, Widget)> tabs,
}) extends StatefulWidget {
  @override
  State<TabStrip> createState() => _TabStripState();
}

class _TabStripState extends State<TabStrip> {
  final _scroll = ScrollController();
  final _selectedTab = GlobalKey();

  @override
  void initState() {
    super.initState();
    _reveal();
  }

  @override
  void didUpdateWidget(TabStrip old) {
    super.didUpdateWidget(old);
    if (old.selected != widget.selected ||
        old.tabs.length != widget.tabs.length) {
      _reveal();
    }
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  void _reveal() => WidgetsBinding.instance.addPostFrameCallback((_) {
    final tab = _selectedTab.currentContext;
    if (!mounted || tab == null) return;
    for (final policy in const [
      ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
      ScrollPositionAlignmentPolicy.keepVisibleAtStart,
    ]) {
      Scrollable.ensureVisible(tab, alignmentPolicy: policy);
    }
  });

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

  @override
  Widget build(BuildContext context) => Listener(
    onPointerSignal: _wheel,
    child: SingleChildScrollView(
      controller: _scroll,
      scrollDirection: .horizontal,
      padding: const EdgeInsets.all(AleraTokens.space6),
      child: Row(
        spacing: AleraTokens.space4,
        children: [
          for (final (id, tab) in widget.tabs)
            KeyedSubtree(
              key: id == widget.selected ? _selectedTab : ValueKey(id),
              child: tab,
            ),
        ],
      ),
    ),
  );
}
