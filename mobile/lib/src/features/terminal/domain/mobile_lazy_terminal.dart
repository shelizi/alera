import 'dart:math' as math;
import 'dart:convert';

import 'package:xterm2/core.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_line_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_portable_checkpoint.dart';

import 'mobile_terminal_scrollback.dart';
import 'terminal_replay_safety_scanner.dart';
import 'mobile_terminal_restore_worker.dart'
    show denyMobileTerminalClipboard, denyMobileTerminalClipboardQuery;

/// One authoritative live parser with a deferred, already parsed main-buffer
/// prefix. History is moved, not replayed or copied into a second emulator.
/// Only complete logical lines may be deferred. The current screen and all
/// active parser state remain in the same Terminal instance.
///
/// The first viewport resize reflows only the retained tail. Older logical
/// lines are reflowed using the same xterm core when requested. A subsequent
/// geometry change first restores the remaining history, preserving ordinary
/// xterm resize semantics instead of reflowing through a different sequence
/// of widths.
final class MobileLazyTerminal extends Terminal {
  MobileLazyTerminal()
    : super(
        maxLines: mobileTerminalScrollbackLines,
        preserveOrphanCombiningMarks: true,
        allowITerm2ClipboardCapture: false,
        allowKittyClipboard: false,
        onClipboardStore: denyMobileTerminalClipboard,
        onClipboardQuery: denyMobileTerminalClipboardQuery,
        reflowWithHiddenCursor: true,
      );

  static const initialRows = 300;
  static const pageRows = 500;
  final _deferred = <BufferLine>[];
  int _archiveWidth = 0;
  bool _resized = false;
  int? _verifiedReplayPrefixBytes;
  MobileRemoteTerminalHistory? _remoteHistory;
  int? _remoteBefore;
  MobileRemoteTerminalPage? _remotePending;
  Future<MobileRemoteTerminalPage?>? _remoteFlight;
  final _remoteWidths = <int>[];
  bool get hasRemoteHistory =>
      _remoteHistory != null && _remoteBefore! > _remoteHistory!.startCursor;

  void attachLineHistory(MobileTerminalLineHistory history) =>
      attachRemoteHistory(history);

  void attachRemoteHistory(MobileRemoteTerminalHistory history) {
    if (_deferred.isNotEmpty || _remoteHistory != null) {
      throw StateError('Terminal history already attached');
    }
    _archiveWidth = history.cols;
    _remoteHistory = history;
    _remoteBefore = history.beforeCursor;
  }

  void _discardRemoteHistory() {
    _remoteHistory = null;
    _remoteBefore = null;
    _remotePending = null;
    _remoteFlight = null;
    _remoteWidths.clear();
  }

  /// Fetch without mutating the visible buffer. The view captures its
  /// reading anchor only after the response has arrived.
  Future<MobileRemoteTerminalPage?> fetchRemoteEarlier() async {
    final history = _remoteHistory;
    final cursor = _remoteBefore;
    if (history == null || cursor == null || cursor <= history.startCursor) {
      return null;
    }
    if (_remotePending != null) return _remotePending;
    final pendingFlight = _remoteFlight;
    if (pendingFlight != null) return pendingFlight;
    final flight = history.previous(cursor).then<MobileRemoteTerminalPage?>((
      page,
    ) {
      if (!identical(_remoteHistory, history) || _remoteBefore != cursor) {
        return null;
      }
      return _remotePending = page;
    });
    _remoteFlight = flight;
    try {
      return await flight;
    } finally {
      if (identical(_remoteFlight, flight)) _remoteFlight = null;
    }
  }

  int applyRemoteEarlier(MobileRemoteTerminalPage page) {
    if (!identical(page.source, _remoteHistory) ||
        page.endCursor != _remoteBefore ||
        isUsingAltBuffer ||
        synchronizedUpdateMode) {
      return 0;
    }
    final capacity = mainBuffer.lines.maxLength - mainBuffer.lines.length;
    if (capacity <= 0) {
      _discardRemoteHistory();
      return 0;
    }
    final rows = switch (page) {
      MobileTerminalPortablePage portable => portable.lines,
      MobileTerminalLinePage line => _decodeIsolatedRows(line),
      _ => throw const FormatException('Unsupported terminal history page'),
    };
    if (rows.length != page.rowCount) {
      throw const FormatException('Invalid remote row count');
    }
    final count = _prepend(
      rows,
      capacity,
      remote: true,
      preserveLogicalLength: page is MobileTerminalPortablePage,
    );
    if (hasRemoteHistory) {
      _remoteBefore = page.startCursor;
      _remotePending = null;
    }
    if (!hasRemoteHistory) _discardRemoteHistory();
    if (count > 0) notifyListeners();
    return count;
  }

  List<BufferLine> _decodeIsolatedRows(MobileTerminalLinePage page) {
    final temp = Terminal(
      maxLines: page.rowCount + 1,
      preserveOrphanCombiningMarks: true,
      allowITerm2ClipboardCapture: false,
      allowKittyClipboard: false,
      reflowWithHiddenCursor: true,
    )..resize(_archiveWidth, 1);
    try {
      temp.write(ascii.decode(page.bytes));
      if (temp.buffer.height != page.rowCount + 1 ||
          temp.buffer.cursorX != 0 ||
          temp.isUsingAltBuffer) {
        throw const FormatException('Terminal line page did not reconstruct');
      }
      final rows = temp.mainBuffer.lines.toList().sublist(0, page.rowCount);
      temp.mainBuffer.lines.clear();
      return rows;
    } finally {
      temp.dispose();
    }
  }

  /// Explicit full-history search must fetch the missing prefix before
  /// running the normal search. Never silently report partial results.
  Future<void> hydrateRemoteHistory() async {
    while (hasRemoteHistory && !isUsingAltBuffer) {
      final page = await fetchRemoteEarlier();
      if (page == null) break;
      if (applyRemoteEarlier(page) == 0 && hasRemoteHistory) {
        throw StateError('Terminal history unavailable during update');
      }
    }
  }

  /// Set only by the background restore worker after parsing the exact
  /// prefix. The live UI consumes the proof once during ownership transfer.
  void verifyReplayPrefix(List<int> bytes) {
    final scanner = TerminalReplaySafetyScanner(allowHistoricalEffects: true);
    _verifiedReplayPrefixBytes = scanner.add(bytes) && scanner.isComplete
        ? bytes.length
        : null;
  }

  bool takeVerifiedReplayPrefix(int length) {
    final verified = _verifiedReplayPrefixBytes == length;
    _verifiedReplayPrefixBytes = null;
    return verified;
  }

  /// Count allocations outside the live xterm ring too. Eight pointer-sized
  /// units per row conservatively cover row/list metadata and the archive
  /// reference, independently of the packed cell allocation.
  int deferredCellUnits(int limit) {
    var units = 0;
    for (final row in _deferred) {
      units += math.max(row.length, row.data.length ~/ 4).toInt() + 8;
      // Combining strings are retained separately from packed cells.
      if (row.hasCombiningCharacters) {
        for (var c = 0; c < row.length; c++) {
          units += ((row.getCombiningCharacters(c)?.length ?? 0) + 7) ~/ 8;
        }
      }
      if (units > limit) return units;
    }
    return units;
  }

  int get deferredRows => _deferred.length;
  bool get hasDeferredHistory => _deferred.isNotEmpty || hasRemoteHistory;

  /// Called exactly once after the worker has parsed the stable prefix.
  /// Do not detach lines with external anchors or hyperlink dictionary IDs:
  /// xterm may prune those while they are outside its buffers.
  void deferHistory() {
    if (_deferred.isNotEmpty || isUsingAltBuffer || synchronizedUpdateMode) {
      return;
    }
    final lines = mainBuffer.lines;
    var cut = lines.length - math.max(initialRows, viewHeight + 16).toInt();
    if (cut <= 0) return;
    while (cut > 0 && lines[cut].isWrapped) {
      cut--;
    }
    if (cut <= 0) return;
    for (var i = 0; i < cut; i++) {
      final line = lines[i];
      if (line.anchors.isNotEmpty) return;
      for (var col = 0; col < line.data.length ~/ 4; col++) {
        if (line.getHyperlinkId(col) != 0) return;
      }
    }
    _archiveWidth = viewWidth;
    _resized = false;
    for (var i = 0; i < cut; i++) {
      _deferred.add(lines[i]);
    }
    lines.trimStart(cut);
  }

  /// Return the actual number of new physical rows inserted above the tail.
  /// When possible keep the page near its target size after width reflow.
  int loadEarlier({int limit = pageRows}) {
    if (limit <= 0 ||
        isUsingAltBuffer ||
        synchronizedUpdateMode ||
        _deferred.isEmpty) {
      return 0;
    }
    final capacity = mainBuffer.lines.maxLength - mainBuffer.lines.length;
    if (capacity <= 0) {
      _deferred.clear();
      return 0;
    }
    final ratio = math.max(1, (_archiveWidth / viewWidth).ceil());
    final sourceLimit = math.max(1, math.min(limit, capacity) ~/ ratio);
    var start = math.max(0, _deferred.length - sourceLimit);
    // Never split a wrapped logical line across pages.
    while (start > 0 && _deferred[start].isWrapped) {
      start--;
    }
    final rows = _deferred.sublist(start);
    _deferred.removeRange(start, _deferred.length);
    final count = _prepend(rows, capacity);
    if (count > 0) notifyListeners();
    return count;
  }

  /// Explicit search and subsequent geometry changes use full hydration.
  /// The complete remaining prefix is reflowed only once.
  void hydrateHistory({bool notify = true}) {
    if (_deferred.isEmpty) return;
    final capacity = mainBuffer.lines.maxLength - mainBuffer.lines.length;
    if (capacity > 0) {
      _prepend(_deferred.toList(), capacity);
    }
    _deferred.clear();
    if (notify && !synchronizedUpdateMode) notifyListeners();
  }

  int _prepend(
    List<BufferLine> rows,
    int capacity, {
    bool remote = false,
    bool preserveLogicalLength = false,
  }) {
    if (rows.isEmpty || capacity <= 0) return 0;
    var prepared = rows;
    final widths = remote
        ? _remoteWidths
        : (_archiveWidth != viewWidth ? [viewWidth] : const <int>[]);
    if (widths.isNotEmpty) {
      // Use the core's own reflow algorithm with a one-row temporary
      // viewport. It receives detached cells, not ANSI, and no parser writes.
      // The capacity bounds the retained result just as a real resize does.
      final temp = Terminal(
        maxLines: math.max(rows.length, capacity),
        reflowWithHiddenCursor: true,
      )..resize(_archiveWidth, 1);
      try {
        temp.mainBuffer.lines.replaceWith(rows);
        for (final width in widths) {
          temp.resize(width, 1);
        }
        prepared = temp.mainBuffer.lines.toList();
        temp.mainBuffer.lines.clear();
      } finally {
        temp.dispose();
      }
    }
    if (prepared.length > capacity) {
      prepared = prepared.sublist(prepared.length - capacity);
      // Once the logical ring is full, older deferred history is evicted.
      _deferred.clear();
      _discardRemoteHistory();
    }
    if (!preserveLogicalLength || widths.isNotEmpty) {
      for (final row in prepared) {
        row.compact();
      }
    }
    final lines = mainBuffer.lines;
    lines.replaceWith([...prepared, ...lines.toList()]);
    if (lines.isFull) {
      _deferred.clear();
      _discardRemoteHistory();
    }
    return prepared.length;
  }

  @override
  void resize(
    int newWidth,
    int newHeight, [
    int? pixelWidth,
    int? pixelHeight,
  ]) {
    if (hasRemoteHistory && newWidth != viewWidth) {
      _remoteWidths.add(newWidth);
    }
    if (_deferred.isNotEmpty &&
        (newWidth != viewWidth || newHeight != viewHeight)) {
      if (_resized || newHeight > mainBuffer.lines.length) {
        hydrateHistory(notify: false);
      }
      _resized = true;
    }
    super.resize(newWidth, newHeight, pixelWidth, pixelHeight);
    if (mainBuffer.lines.isFull) {
      _deferred.clear();
      _discardRemoteHistory();
    }
  }

  @override
  void write(String data) {
    super.write(data);
    if (mainBuffer.lines.isFull) {
      _deferred.clear();
      _discardRemoteHistory();
    }
  }

  @override
  void eraseScrollbackOnly() {
    if (!isUsingAltBuffer) {
      _deferred.clear();
      _discardRemoteHistory();
    }
    super.eraseScrollbackOnly();
  }

  @override
  void clear() {
    if (!isUsingAltBuffer) {
      _deferred.clear();
      _discardRemoteHistory();
    }
    super.clear();
  }

  @override
  void reset() {
    _deferred.clear();
    _discardRemoteHistory();
    super.reset();
  }

  @override
  void dispose() {
    _verifiedReplayPrefixBytes = null;
    _deferred.clear();
    _discardRemoteHistory();
    super.dispose();
  }
}
