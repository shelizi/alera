import 'package:flutter/widgets.dart';

/// Keep a recently visible terminal's element tree and live parser without
/// painting it, taking focus, or relaying the selected tab's keyboard-driven
/// constraint changes to the hidden PTY.
class WarmWorkspaceTabSlot extends StatefulWidget {
  const WarmWorkspaceTabSlot({
    super.key,
    required this.active,
    required this.child,
  });

  final bool active;
  final Widget child;

  @override
  State<WarmWorkspaceTabSlot> createState() => _WarmWorkspaceTabSlotState();
}

class _WarmWorkspaceTabSlotState extends State<WarmWorkspaceTabSlot> {
  BoxConstraints? _visibleConstraints;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      if (widget.active || _visibleConstraints == null) {
        _visibleConstraints = constraints;
      }
      final retained = _visibleConstraints!;
      return Offstage(
        offstage: !widget.active,
        child: OverflowBox(
          minWidth: retained.minWidth,
          maxWidth: retained.maxWidth,
          minHeight: retained.minHeight,
          maxHeight: retained.maxHeight,
          // Do not mute TickerMode here: Riverpod pauses Consumer listeners
          // along with tickers, hiding driver-reclaim and connection errors.
          child: ExcludeFocus(
            excluding: !widget.active,
            child: IgnorePointer(ignoring: !widget.active, child: widget.child),
          ),
        ),
      );
    },
  );
}
