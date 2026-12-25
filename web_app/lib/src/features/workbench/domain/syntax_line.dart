import 'package:alera_mobile/remote_client.dart';

/// The colored parts of the line from [start] to [end], in order and complete.
/// [tokens] are sorted and do not overlap, but may span several lines.
List<(String, MobileSyntaxKind?)> syntaxLine(
  String text,
  int start,
  int end,
  List<MobileSyntaxToken> tokens,
) {
  var low = 0;
  var high = tokens.length;
  while (low < high) {
    final middle = (low + high) ~/ 2;
    if (tokens[middle].end <= start) {
      low = middle + 1;
    } else {
      high = middle;
    }
  }
  final parts = <(String, MobileSyntaxKind?)>[];
  var offset = start;
  for (var i = low; i < tokens.length && tokens[i].start < end; i++) {
    final token = tokens[i];
    final from = token.start < offset ? offset : token.start;
    final to = token.end > end ? end : token.end;
    if (from > offset) parts.add((text.substring(offset, from), null));
    parts.add((text.substring(from, to), token.kind));
    offset = to;
  }
  if (offset < end) parts.add((text.substring(offset, end), null));
  return parts;
}
