/// One changed line of a patch, and where it is among the lines that changed
/// together with it.
class const PatchAnchor({
  /// The line with its `+` or `-`.
  required final String text,
  required final int index,

  /// Whether the Host can take single lines out of this change. It cannot when
  /// a different number of lines replaces the old ones.
  required final bool splits,
}) {
  static final _header = RegExp(r'^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@');

  /// The line with this [number] in the old or in the new version.
  static PatchAnchor? find(
    String patch, {
    required bool old,
    required int number,
  }) {
    final wanted = old ? '-' : '+';
    var oldLine = 0;
    var newLine = 0;
    var inHunk = false;
    var removed = 0;
    var added = 0;
    (String, int)? found;
    for (final raw in patch.split('\n')) {
      final line = raw.endsWith('\r') ? raw.substring(0, raw.length - 1) : raw;
      final header = _header.firstMatch(line);
      final kind = header != null || !inHunk || line.isEmpty ? '' : line[0];
      if (kind == r'\') continue;
      if (kind == '-' || kind == '+') {
        final at = kind == '-' ? oldLine++ : newLine++;
        final index = kind == '-' ? removed++ : added++;
        if (kind == wanted && at == number) found = (line, index);
        continue;
      }
      if (found != null) break;
      removed = added = 0;
      if (header != null) {
        oldLine = int.parse(header[1]!);
        newLine = int.parse(header[2]!);
        inHunk = true;
      } else if (line.startsWith('diff --git ')) {
        inHunk = false;
      } else {
        oldLine++;
        newLine++;
      }
    }
    if (found case (final text, final index)) {
      return .new(
        text: text,
        index: index,
        splits: removed == 0 || added == 0 || removed == added,
      );
    }
    return null;
  }
}
