import 'package:xterm2/xterm.dart';

const mobileTerminalSearchLimit = 500;
const mobileTerminalSearchQueryLimit = 256;

/// Do not expose terminal-concealed content in the new plain-text surfaces.
/// Match the existing cached terminal preview's conservative row policy.
bool terminalLineIsVisible(BufferLine line) {
  for (var x = 0; x < line.length; x++) {
    final foreground = line.getForeground(x);
    if ((line.getAttributes(x) & CellAttr.invisible) != 0 ||
        (foreground != 0 && foreground == line.getBackground(x))) {
      return false;
    }
  }
  return true;
}

class _ObservedRow {
  _ObservedRow(BufferLine line)
    : ref = WeakReference(line),
      text = line.getText(),
      wrapped = line.isWrapped;
  final WeakReference<BufferLine> ref;
  final String text;
  final bool wrapped;

  bool stillMatches(BufferLine line) =>
      identical(ref.target, line) &&
      line.isWrapped == wrapped &&
      terminalLineIsVisible(line) &&
      line.getText() == text;
}

/// The search result is a bounded read-only observation. Never use its old
/// integer row index as an address into a live or replaced buffer.
class MobileTerminalOutputHit {
  MobileTerminalOutputHit._(
    this._rows,
    this._rangeText, {
    required Terminal terminal,
    required this.text,
    required this.observedLine,
    required this.preview,
    required BufferRangeLine range,
  }) : _terminal = WeakReference(terminal),
       _buffer = WeakReference(terminal.buffer),
       _width = terminal.viewWidth,
       _beginColumn = range.begin.x,
       _endColumn = range.end.x;

  final String text;
  final int observedLine;
  final String preview;
  final WeakReference<Terminal> _terminal;
  final WeakReference<Buffer> _buffer;
  final int _width;
  final int _beginColumn;
  final int _endColumn;
  final String _rangeText;
  final List<_ObservedRow> _rows;

  BufferRangeLine? resolve(Terminal terminal) {
    if (!identical(_terminal.target, terminal) ||
        !identical(_buffer.target, terminal.buffer) ||
        _width != terminal.viewWidth) {
      return null;
    }
    final buffer = terminal.buffer;
    final first = _rows.first.ref.target;
    if (first == null || !first.attached) return null;
    final index = first.index;
    if (index < 0 || index + _rows.length > buffer.lines.length) return null;
    for (var i = 0; i < _rows.length; i++) {
      if (!_rows[i].stillMatches(buffer.lines[index + i])) return null;
    }
    final range = BufferRangeLine(
      CellOffset(_beginColumn, index),
      CellOffset(_endColumn, index + _rows.length - 1),
    );
    return buffer.getText(range) == _rangeText ? range : null;
  }
}

class MobileTerminalOutputSearchResult {
  const MobileTerminalOutputSearchResult({
    required this.hits,
    required this.lineCount,
    required this.alternateScreen,
    required this.limited,
  });

  final List<MobileTerminalOutputHit> hits;
  final int lineCount;
  final bool alternateScreen;
  final bool limited;
}

/// Reuse xterm's Unicode/cell-aware literal search, including soft wraps.
/// Only capture rows intersecting a hit, never duplicate all scrollback.
/// Limit results and evidence to bounded memory.
MobileTerminalOutputSearchResult searchMobileTerminalOutput(
  Terminal terminal,
  String query, {
  bool caseSensitive = false,
}) {
  if (query.length > mobileTerminalSearchQueryLimit) {
    throw ArgumentError('Search query is too long.');
  }
  final buffer = terminal.buffer;
  final raw = terminal.search(
    query,
    caseSensitive: caseSensitive,
    maxResults: mobileTerminalSearchLimit + 1,
  );
  final hits = <MobileTerminalOutputHit>[];
  final observedRows = <BufferLine, _ObservedRow>{};
  var observedChars = 0;
  var limited = raw.length > mobileTerminalSearchLimit;
  for (final match in raw.take(mobileTerminalSearchLimit)) {
    final range = match.range.normalized;
    final begin = range.begin.y;
    final end = range.end.y;
    if (begin < 0 || end >= buffer.lines.length || end - begin >= 128) {
      limited = true;
      continue;
    }
    final rows = <_ObservedRow>[];
    var visible = true;
    for (var i = begin; i <= end; i++) {
      final line = buffer.lines[i];
      if (!terminalLineIsVisible(line)) {
        visible = false;
        break;
      }
      final existing = observedRows[line];
      final row = existing ?? _ObservedRow(line);
      if (existing == null) {
        if (observedChars + row.text.length > 512 * 1024) {
          limited = true;
          visible = false;
          break;
        }
        observedChars += row.text.length;
        observedRows[line] = row;
      }
      rows.add(row);
    }
    if (!visible) continue;
    // Keep previews small even for a very wide Host terminal.
    final preview = rows.map((row) => row.text).join('\n');
    hits.add(
      MobileTerminalOutputHit._(
        rows,
        buffer.getText(range),
        terminal: terminal,
        text: match.text,
        observedLine: begin + 1,
        preview: String.fromCharCodes(preview.runes.take(400)),
        range: range,
      ),
    );
  }
  return MobileTerminalOutputSearchResult(
    hits: List.unmodifiable(hits),
    lineCount: buffer.lines.length,
    alternateScreen: terminal.isUsingAltBuffer,
    limited: limited,
  );
}

/// Explicit local copy action; do not send a Ctrl-C to the PTY.
/// Reject concealed and oversized ranges rather than silently truncating.
String? copyableMobileTerminalSelection(
  Terminal terminal,
  BufferRange selection,
) {
  final range = selection.normalized;
  final buffer = terminal.buffer;
  if (range.begin.y < 0 ||
      range.end.y >= buffer.lines.length ||
      range.end.y - range.begin.y >= 2000) {
    return null;
  }
  for (var row = range.begin.y; row <= range.end.y; row++) {
    if (!terminalLineIsVisible(buffer.lines[row])) return null;
  }
  final text = buffer.getText(range, true);
  return text.length > 64 * 1024 ? null : text;
}
