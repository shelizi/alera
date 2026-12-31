import 'package:flutter/material.dart';

/// One line that leaves out its middle where it does not fit, so that the
/// start and the end of a path stay readable.
class ManagementMiddleText extends StatelessWidget {
  const ManagementMiddleText(this.text, {super.key, this.style});
  final String text;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, size) {
      final drawn = DefaultTextStyle.of(context).style.merge(style);
      final painter = TextPainter(
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
        maxLines: 1,
      );
      bool fits(String value) {
        painter.text = TextSpan(text: value, style: drawn);
        painter.layout();
        return painter.width <= size.maxWidth;
      }

      var shown = text;
      if (!fits(shown)) {
        final letters = text.characters.toList();
        // The most characters that fit, half from each end.
        String cut(int kept) =>
            '${letters.take(kept ~/ 2).join()}…'
            '${letters.skip(letters.length - (kept - kept ~/ 2)).join()}';
        var low = 0;
        var high = letters.length - 1;
        while (low < high) {
          final middle = (low + high + 1) ~/ 2;
          fits(cut(middle)) ? low = middle : high = middle - 1;
        }
        shown = cut(low);
      }
      painter.dispose();
      return Text(
        shown,
        maxLines: 1,
        softWrap: false,
        style: style,
        semanticsLabel: text,
      );
    },
  );
}
