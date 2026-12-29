import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'management_code_highlight.dart';

/// A text with its line numbers that begins near [line]. Lines do not wrap, so
/// the place of each is known before it is drawn.
class ManagementFileLines extends StatefulWidget {
  const ManagementFileLines({
    super.key,
    required this.text,
    required this.line,
  });
  final String text;
  final int line;

  @override
  State<ManagementFileLines> createState() => _ManagementFileLinesState();
}

class _ManagementFileLinesState extends State<ManagementFileLines> {
  late final _lines = widget.text.split('\n');

  /// The last one when the file became shorter.
  late final _line = widget.line.clamp(1, _lines.length);
  ScrollController? _down;
  final _across = ScrollController();

  @override
  void dispose() {
    _down?.dispose();
    _across.dispose();
    super.dispose();
  }

  /// In widths of `0`. Letters of other scripts can take two.
  static int _length(String line) {
    var length = 0;
    for (final unit in line.codeUnits) {
      length += unit == 9
          ? 8
          : unit < 0x1100
          ? 1
          : 2;
    }
    return length;
  }

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final style = managementCodeBase(Theme.of(context).brightness)
        .copyWith(color: colors.onSurface, height: 1.5);
    final one = TextPainter(
      text: TextSpan(text: '0', style: style),
      textDirection: TextDirection.ltr,
      textScaler: MediaQuery.textScalerOf(context),
    )..layout();
    final (width, height) = (one.width, one.height);
    one.dispose();
    final numbers = '${_lines.length}'.length * width + 28;
    final longest = _lines.fold(
      0,
      (most, line) => math.max(most, _length(line)),
    );
    return LayoutBuilder(
      builder: (context, box) {
        final above = box.maxHeight / 3;
        final down = _down ??= ScrollController(
          initialScrollOffset: math.max(0, (_line - 1) * height - above),
        );
        final list = SelectionArea(
          child: ListView.builder(
            controller: down,
            itemExtent: height,
            itemCount: _lines.length,
            itemBuilder: (_, index) => ColoredBox(
              key: index + 1 == _line
                  ? const Key('management-linked-line')
                  : null,
              color: index + 1 == _line
                  ? colors.primary.withValues(alpha: 0.18)
                  : Colors.transparent,
              child: Row(
                children: [
                  SelectionContainer.disabled(
                    child: SizedBox(
                      width: numbers,
                      child: Padding(
                        padding: const EdgeInsets.only(right: 16),
                        child: Text(
                          '${index + 1}',
                          textAlign: TextAlign.right,
                          style: style.copyWith(color: colors.onSurfaceVariant),
                        ),
                      ),
                    ),
                  ),
                  Expanded(
                    child: Text(
                      _lines[index],
                      softWrap: false,
                      overflow: TextOverflow.visible,
                      maxLines: 1,
                      style: style,
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
        return Scrollbar(
          controller: _across,
          child: Scrollbar(
            controller: down,
            notificationPredicate: (news) => news.depth == 1,
            child: SingleChildScrollView(
              controller: _across,
              scrollDirection: Axis.horizontal,
              child: SizedBox(
                width: math.max(box.maxWidth, numbers + longest * width + 24),
                child: list,
              ),
            ),
          ),
        );
      },
    );
  }
}
