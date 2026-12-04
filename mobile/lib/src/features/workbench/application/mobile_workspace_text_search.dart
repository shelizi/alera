/// Literal, Unicode-safe search over the already downloaded file preview.
/// Match and column offsets use UTF-16 code units, just like Flutter editors.
const maxMobileWorkspaceTextSearchMatches = 5000;
const maxMobileWorkspaceTextSearchQueryLength = 256;

class const MobileWorkspaceTextHit({
  required final int start,
  required final int end,
  required final int lineStart,
  required final int lineEnd,
  required final int lineNumber,
}) {
  int get column => start - lineStart + 1;
}

class const MobileWorkspaceTextSearchResult({
  required final List<MobileWorkspaceTextHit> hits,
  required final bool limited,
});

bool isValidMobileWorkspaceTextQuery(String query) =>
    query.isNotEmpty &&
    query.length <= maxMobileWorkspaceTextSearchQueryLength &&
    !query.contains('\n') &&
    !query.contains('\r');

MobileWorkspaceTextSearchResult searchMobileWorkspaceText(
  String text,
  String query, {
  bool caseSensitive = false,
}) {
  if (!isValidMobileWorkspaceTextQuery(query)) {
    return const MobileWorkspaceTextSearchResult(hits: [], limited: false);
  }
  final pattern = RegExp(
    RegExp.escape(query),
    caseSensitive: caseSensitive,
    unicode: true,
  );
  final hits = <MobileWorkspaceTextHit>[];
  var lineStart = 0;
  var lineNumber = 1;
  var lineEnd = text.indexOf('\n');
  if (lineEnd < 0) lineEnd = text.length;
  var limited = false;
  for (final match in pattern.allMatches(text)) {
    if (hits.length == maxMobileWorkspaceTextSearchMatches) {
      limited = true;
      break;
    }
    // Advance monotonically; do not rescan a long line for every match.
    while (match.start >= lineEnd && lineEnd < text.length) {
      lineStart = lineEnd + 1;
      lineNumber++;
      lineEnd = text.indexOf('\n', lineStart);
      if (lineEnd < 0) lineEnd = text.length;
    }
    final displayEnd = lineEnd > lineStart && text.codeUnitAt(lineEnd - 1) == 13
        ? lineEnd - 1
        : lineEnd;
    hits.add(
      MobileWorkspaceTextHit(
        start: match.start,
        end: match.end,
        lineStart: lineStart,
        lineEnd: displayEnd,
        lineNumber: lineNumber,
      ),
    );
  }
  return MobileWorkspaceTextSearchResult(
    hits: List.unmodifiable(hits),
    limited: limited,
  );
}

class const MobileWorkspaceTextExcerpt({
  required final String before,
  required final String matched,
  required final String after,
  required final bool leadingOmitted,
  required final bool trailingOmitted,
});

/// Keep snippets small even for generated files containing very long lines.
/// Never split a supplementary Unicode character at a clipping boundary.
MobileWorkspaceTextExcerpt mobileWorkspaceTextExcerpt(
  String text,
  MobileWorkspaceTextHit hit, {
  int contextLength = 80,
}) {
  assert(contextLength >= 0);
  var start = (hit.start - contextLength).clamp(hit.lineStart, hit.start);
  var end = (hit.end + contextLength).clamp(hit.end, hit.lineEnd);
  if (start > hit.lineStart &&
      start < text.length &&
      _isLowSurrogate(text.codeUnitAt(start))) {
    start--;
  }
  if (end < hit.lineEnd &&
      end > hit.end &&
      _isHighSurrogate(text.codeUnitAt(end - 1))) {
    end++;
  }
  return MobileWorkspaceTextExcerpt(
    before: text.substring(start, hit.start),
    matched: text.substring(hit.start, hit.end),
    after: text.substring(hit.end, end),
    leadingOmitted: start > hit.lineStart,
    trailingOmitted: end < hit.lineEnd,
  );
}

bool _isLowSurrogate(int value) => value >= 0xdc00 && value <= 0xdfff;
bool _isHighSurrogate(int value) => value >= 0xd800 && value <= 0xdbff;
