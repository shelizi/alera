import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';

/// Words that show only their beginning while they take more than [lines], so
/// what follows stays in view.
class ManagementFoldedText extends StatefulWidget {
  const ManagementFoldedText(
    this.text, {
    super.key,
    this.style,
    this.lines = 4,
    this.slack = 0,
    this.arrow = false,
    this.touch = false,
  });
  final String text;
  final TextStyle? style;
  final int lines;

  /// So many more lines are shown as well, as hiding them would save little.
  final int slack;

  /// Whether the button to show more has an arrow, so it is not overlooked.
  final bool arrow;
  final bool touch;

  @override
  State<ManagementFoldedText> createState() => _ManagementFoldedTextState();
}

class _ManagementFoldedTextState extends State<ManagementFoldedText> {
  bool _open = false;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final style = DefaultTextStyle.of(context).style.merge(widget.style);
      final painter = TextPainter(
        text: TextSpan(text: widget.text, style: style),
        maxLines: widget.lines + widget.slack,
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
        locale: Localizations.maybeLocaleOf(context),
      )..layout(maxWidth: constraints.maxWidth);
      final folds = painter.didExceedMaxLines;
      painter.dispose();
      final open = _open || !folds;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            widget.text,
            style: style,
            maxLines: open ? null : widget.lines,
            overflow: open ? null : TextOverflow.ellipsis,
          ),
          if (folds)
            // A button is no part of the words that are copied.
            SelectionContainer.disabled(
              child: TextButton(
                key: const Key('management-folded-text'),
                style: TextButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                  padding: const EdgeInsets.symmetric(horizontal: 4),
                  minimumSize: Size(0, widget.touch ? 40 : 26),
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  foregroundColor: ManagementColors.link,
                  textStyle: Theme.of(context).textTheme.labelMedium,
                ),
                onPressed: () => setState(() => _open = !_open),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  spacing: 2,
                  children: [
                    ManagementText(_open ? 'Show Less' : 'Show More'),
                    if (widget.arrow)
                      Icon(
                        _open ? Icons.expand_less : Icons.expand_more,
                        size: 16,
                      ),
                  ],
                ),
              ),
            ),
        ],
      );
    },
  );
}
