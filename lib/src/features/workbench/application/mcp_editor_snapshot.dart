/// Pure read-only editor inspection. All offsets and columns are Unicode
/// scalar positions, not UTF-16 code units or file-byte offsets.
Map<String, Object?>? inspectMcpEditorText({
  required String text,
  required bool dirty,
  required String action,
  required Map arguments,
}) {
  if (action == 'read_editor_tab') {
    final offset = arguments['offset'];
    final maxChars = arguments['maxChars'];
    if (offset is! int ||
        offset < 0 ||
        offset > 16777216 ||
        maxChars is! int ||
        maxChars < 1 ||
        maxChars > 1024)
      return null;
    final page = StringBuffer();
    var count = 0;
    for (final rune in text.runes) {
      if (count >= offset && count - offset < maxChars) {
        page.writeCharCode(rune);
      }
      count++;
      if (count > 16777216) return null;
    }
    if (offset > count) return null;
    final end = (offset + maxChars).clamp(0, count).toInt();
    return <String, Object?>{
      'text': page.toString(),
      'offset': offset,
      'nextOffset': end < count ? end : null,
      'totalChars': count,
      'dirty': dirty,
    };
  }
  if (action != 'search_editor_tab') return null;
  final query = arguments['query'];
  if (query is! String ||
      query.trim().isEmpty ||
      query.length > 512 ||
      text.length > 16777216)
    return null;
  final match = RegExp(
    RegExp.escape(query),
    caseSensitive: false,
    unicode: true,
  ).firstMatch(text);
  if (match == null) return <String, Object?>{'found': false, 'dirty': dirty};
  var line = 1;
  var lineStart = 0;
  for (var i = 0; i < match.start; i++) {
    if (text.codeUnitAt(i) == 10) {
      line++;
      lineStart = i + 1;
    }
  }
  final column = text.substring(lineStart, match.start).runes.length + 1;
  // Clip on Unicode scalar boundaries, never split a surrogate pair.
  var start = (match.start - 80).clamp(0, text.length).toInt();
  var end = (match.end + 80).clamp(0, text.length).toInt();
  if (start > 0 && _mcpLowSurrogate(text.codeUnitAt(start))) start--;
  if (end < text.length && _mcpLowSurrogate(text.codeUnitAt(end))) end++;
  final snippet = String.fromCharCodes(
    text.substring(start, end).runes.take(512),
  );
  return <String, Object?>{
    'found': true,
    'snippet': snippet,
    'line': line,
    'column': column,
    'dirty': dirty,
  };
}

bool _mcpLowSurrogate(int value) => value >= 0xdc00 && value <= 0xdfff;
