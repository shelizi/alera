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
  // Deliberately generous, so the estimate only ever errs towards measuring:
  // Latin glyphs stay within 1 em, CJK within 1.5 em per code unit and a line
  // of a fallback font within 1.8 em.
  static const double _asciiEm = 1;
  static const double _otherEm = 1.5;
  static const double _lineEm = 1.8;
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

  /// A cheap upper bound of the laid out height, from the length and the line
  /// breaks alone. False means the message certainly fits.
  @visibleForTesting
  static bool mayBeTallerThan(
    String message, {
    required double height,
    required double width,
    required double fontSize,
    double? lineHeight,
    double letterSpacing = 0,
  }) {
    if (width <= 0) {
      return true;
    }
    final line = fontSize * math.max(lineHeight ?? 0, _lineEm);
    final room = height - _padding.vertical;
    var lines = 0;
    var used = 0.0;
    for (var index = 0; index <= message.length; index += 1) {
      final unit = index == message.length ? 0x0a : message.codeUnitAt(index);
      if (unit == 0x0a || unit == 0x0d || unit == 0x2028 || unit == 0x2029) {
        // Wrapping at word ends can leave each line half empty.
        lines += used <= width ? 1 : 2 * (used / width).ceil();
        if (lines * line > room) {
          return true;
        }
        used = 0;
      } else {
        used += fontSize * (unit < 0x80 ? _asciiEm : _otherEm) + letterSpacing;
      }
    }
    return false;
  }

  bool _isTallerThan(
    BuildContext context,
    double height,
    double screenWidth,
    TextScaler textScaler,
  ) {
    final style = TooltipTheme.of(context).textStyle;
    final width = math.max<double>(
      0,
      math.min(maxWidth, screenWidth) - _padding.horizontal,
    );
    // Rows rebuild often while an Agent works, so most messages must not pay
    // for a text layout.
    if (!mayBeTallerThan(
      message,
      height: height,
      width: width,
      fontSize: textScaler.scale(style?.fontSize ?? 14),
      lineHeight: style?.height,
      letterSpacing: math.max(0, style?.letterSpacing ?? 0),
    )) {
      return false;
    }
    final painter = TextPainter(
      text: TextSpan(text: message, style: style),
      textDirection: Directionality.of(context),
      textScaler: textScaler,
    )..layout(maxWidth: width);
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
