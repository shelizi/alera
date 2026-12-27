import 'package:alera_mobile/remote_client.dart';
import 'package:flutter/material.dart';

/// One line of text with every match of [query] marked.
class const HighlightedText(
  final String text, {
  super.key,
  required final String query,
  final TextStyle? style,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final needle = query.trim();
    final spans = <TextSpan>[];
    var end = 0;
    if (needle.isNotEmpty) {
      final matches = RegExp(
        RegExp.escape(needle),
        caseSensitive: false,
      ).allMatches(text);
      for (final match in matches) {
        spans
          ..add(.new(text: text.substring(end, match.start)))
          ..add(
            .new(
              text: match[0],
              style: const TextStyle(
                color: AleraTokens.foreground,
                backgroundColor: AleraTokens.accentSubtle,
                fontWeight: .w700,
              ),
            ),
          );
        end = match.end;
      }
    }
    spans.add(.new(text: text.substring(end)));
    return Text.rich(
      TextSpan(children: spans),
      maxLines: 1,
      overflow: .ellipsis,
      style: style,
    );
  }
}
