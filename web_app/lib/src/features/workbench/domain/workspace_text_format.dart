import 'dart:convert';

/// How a file writes its line breaks and whether it starts with a byte order
/// mark. A browser text field turns every line break into `\n` and decoding
/// drops the mark, so both have to be put back when saving.
class const WorkspaceTextFormat({
  final String lineBreak = '\n',
  final bool byteOrderMark = false,
}) {
  static final _lineBreaks = RegExp('\r\n|\r|\n');
  static const _mark = '\uFEFF';

  /// Null when the file mixes line breaks, which editing would rewrite.
  static WorkspaceTextFormat? of(String text, {required int totalBytes}) {
    final found = {for (final match in _lineBreaks.allMatches(text)) match[0]!};
    if (found.length > 1) return null;
    return WorkspaceTextFormat(
      lineBreak: found.firstOrNull ?? '\n',
      byteOrderMark: totalBytes == utf8.encode(text).length + 3,
    );
  }

  static String normalize(String text) => text.replaceAll(_lineBreaks, '\n');

  String encode(String text) =>
      (byteOrderMark ? _mark : '') +
      normalize(text).replaceAll('\n', lineBreak);
}
