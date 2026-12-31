/// Whether [source] ends inside a fenced block, as a message that is still
/// being written does.
bool managementEndsInFence(String source) {
  final fence = RegExp(
    r'^[ \t>]*(?:(?:[-*+]|\d+[.)])[ \t]+)?(`{3,}|~{3,})(.*)$',
  );
  String? open;
  for (final line in source.split('\n')) {
    final found = fence.firstMatch(line.trimRight());
    if (found == null) continue;
    final marks = found[1]!;
    if (open == null) {
      open = marks;
    } else if (marks[0] == open[0] &&
        marks.length >= open.length &&
        found[2]!.trim().isEmpty) {
      open = null;
    }
  }
  return open != null;
}

/// Whether the block with the words [code] is the unfinished end of [source].
bool managementStillWriting(String source, String code) =>
    managementEndsInFence(source) &&
    source.trimRight().endsWith(code.trimRight().split('\n').last.trim());
