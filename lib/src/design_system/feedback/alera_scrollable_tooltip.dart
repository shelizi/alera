import 'dart:math' as math;

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';

/// A [Tooltip] that keeps a long message inside the window.
///
/// A message that fits is an ordinary tooltip. A taller one is capped, lets the
/// pointer move into it and scrolls with the wheel. Only that one takes the
/// pointer, so short tooltips never cover what is below their trigger.
class const AleraScrollableTooltip({
  super.key,
  required final String message,
  required final Widget child,
}) extends StatelessWidget {
  static const double maxWidth = 480;
  static const double maxHeight = 480;
  static const EdgeInsets _padding = EdgeInsets.symmetric(
    horizontal: AleraTokens.space8,
    vertical: AleraTokens.space4,
  );

  @override
  Widget build(BuildContext context) {
    final screen = MediaQuery.sizeOf(context);
    final textScaler = MediaQuery.textScalerOf(context);
    // Half the window always leaves room above or below the trigger.
    final height = math.max(
      AleraTokens.space32,
      math.min(maxHeight, screen.height / 2 - AleraTokens.space32),
    );
    final overflows = _isTallerThan(context, height, screen.width, textScaler);
    return Tooltip(
      message: overflows ? null : message,
      richMessage: overflows
          ? WidgetSpan(
              child: _ScrollingMessage(
                message: message,
                // The tooltip scales an embedded widget as a whole.
                maxHeight: (height - _padding.vertical) / textScaler.scale(1),
              ),
            )
          : null,
      constraints: const BoxConstraints(maxWidth: maxWidth),
      padding: overflows ? _padding : null,
      ignorePointer: overflows ? false : null,
      // Time to cross the gap between the trigger and the tooltip.
      exitDuration: overflows ? AleraTokens.durationSlow : null,
      // An embedded widget has no plain text for the tooltip to announce.
      child: Semantics(tooltip: overflows ? message : null, child: child),
    );
  }

  bool _isTallerThan(
    BuildContext context,
    double height,
    double screenWidth,
    TextScaler textScaler,
  ) {
    final painter =
        TextPainter(
          text: TextSpan(
            text: message,
            style: TooltipTheme.of(context).textStyle,
          ),
          textDirection: Directionality.of(context),
          textScaler: textScaler,
        )..layout(
          maxWidth: math.max(
            0,
            math.min(maxWidth, screenWidth) - _padding.horizontal,
          ),
        );
    final taller = painter.height + _padding.vertical > height;
    painter.dispose();
    return taller;
  }
}

class const _ScrollingMessage({
  required final String message,
  required final double maxHeight,
}) extends StatefulWidget {
  @override
  State<_ScrollingMessage> createState() => _ScrollingMessageState();
}

class _ScrollingMessageState extends State<_ScrollingMessage> {
  final ScrollController _controller = ScrollController();

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return ConstrainedBox(
      constraints: BoxConstraints(maxHeight: widget.maxHeight),
      child: ScrollConfiguration(
        behavior: ScrollConfiguration.of(context).copyWith(scrollbars: false),
        // Dragging would close the tooltip, so the bar only shows the position.
        child: Scrollbar(
          controller: _controller,
          thumbVisibility: true,
          interactive: false,
          child: SingleChildScrollView(
            controller: _controller,
            padding: const EdgeInsets.only(right: AleraTokens.space8),
            child: Text(widget.message, textScaler: TextScaler.noScaling),
          ),
        ),
      ),
    );
  }
}
