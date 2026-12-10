import 'dart:async';
import 'dart:convert';
import 'dart:isolate';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:xterm2/core.dart';

import 'mobile_terminal_scrollback.dart';

/// Immutable, read-only rows of a single restored terminal recording.
/// Never feed these rows back into the live PTY parser as ANSI text.
final class MobileTerminalHistoryRow {
  MobileTerminalHistoryRow({
    required this.index,
    required this.length,
    required this.wrapped,
    required Uint32List cells,
    required Map<int, String> combining,
    required Map<int, int> underlineColors,
    required Map<int, String> hyperlinks,
  }) : cells = cells.asUnmodifiableView(),
       combining = Map.unmodifiable(combining),
       underlineColors = Map.unmodifiable(underlineColors),
       hyperlinks = Map.unmodifiable(hyperlinks);

  final int index;
  final int length;
  final bool wrapped;
  // Four words per allocated cell: foreground, background, flags, content.
  // Compact rows may omit trailing zero cells; [length] remains logical.
  final Uint32List cells;
  final Map<int, String> combining;
  final Map<int, int> underlineColors;
  final Map<int, String> hyperlinks;
}

final class MobileTerminalHistoryPage {
  MobileTerminalHistoryPage({
    required this.start,
    required this.end,
    required this.totalRows,
    required this.cols,
    required this.viewportRows,
    required this.alternateScreen,
    required this.cursorX,
    required this.cursorY,
    required List<MobileTerminalHistoryRow> rows,
  }) : rows = List.unmodifiable(rows);

  final int start;
  final int end;
  final int totalRows;
  final int cols;
  final int viewportRows;
  final bool alternateScreen;
  final int cursorX;
  final int cursorY;
  final List<MobileTerminalHistoryRow> rows;

  bool get hasEarlier => start > 0;
}

/// Background read-only projection of an authenticated terminal snapshot.
///
/// It keeps the parser and old cells in the worker, returning just the newest
/// page initially. A stable, exclusive row cursor fetches preceding pages.
/// The worker never subscribes to live output, emits PTY input, or accesses
/// the clipboard. The caller must close it when its attachment changes.
/// This is a history reader, not an authoritative live terminal replica.
final class MobileTerminalHistoryProjection {
  MobileTerminalHistoryProjection._(this._responses) {
    _subscription = _responses.listen(_onMessage);
  }

  static const initialRows = 300;
  static const maxPageRows = 500;
  static const maxPageCells = 32000;
  static const maxSnapshotBytes = 16 * 1024 * 1024;
  static const maxHistoryCells = 8000000;
  static const _timeout = Duration(seconds: 30);

  final ReceivePort _responses;
  late final StreamSubscription<dynamic> _subscription;
  final _ready = Completer<SendPort>();
  final _pending = <int, Completer<MobileTerminalHistoryPage>>{};
  Isolate? _worker;
  SendPort? _commands;
  int _nextRequest = 0;
  bool _closed = false;
  late final MobileTerminalHistoryPage initialPage;

  static Future<MobileTerminalHistoryProjection> open({
    required List<int> snapshot,
    required int cols,
    required int rows,
  }) async {
    if (snapshot.length > maxSnapshotBytes ||
        cols < 1 ||
        cols > 1024 ||
        rows < 1 ||
        rows > 512) {
      throw ArgumentError('Terminal history exceeds projection limits');
    }
    final reader = MobileTerminalHistoryProjection._(ReceivePort());
    // Attach a handler before spawning so even early worker exit is observed.
    final ready = reader._ready.future.timeout(_timeout);
    try {
      reader._worker = await Isolate.spawn(
        _historyWorker,
        (
          reader._responses.sendPort,
          TransferableTypedData.fromList([
            snapshot is Uint8List ? snapshot : Uint8List.fromList(snapshot),
          ]),
          cols,
          rows,
        ),
        onError: reader._responses.sendPort,
        onExit: reader._responses.sendPort,
        errorsAreFatal: true,
        debugName: 'mobile-terminal-history',
      );
      reader._commands = await ready;
      reader.initialPage = await reader._request(null, initialRows);
      return reader;
    } catch (_) {
      reader.close();
      rethrow;
    }
  }

  Future<MobileTerminalHistoryPage> previous({
    required int before,
    int limit = maxPageRows,
  }) {
    if (before < 0 ||
        before > initialPage.totalRows ||
        limit < 1 ||
        limit > maxPageRows) {
      throw RangeError('Invalid terminal history cursor or page size');
    }
    return _request(before, limit);
  }

  Future<MobileTerminalHistoryPage> _request(int? before, int limit) async {
    if (_closed || _commands == null) {
      throw StateError('Terminal history projection is closed');
    }
    final id = ++_nextRequest;
    final result = Completer<MobileTerminalHistoryPage>();
    _pending[id] = result;
    _commands!.send((id, before, limit));
    try {
      return await result.future.timeout(_timeout);
    } on TimeoutException {
      close();
      rethrow;
    } finally {
      _pending.remove(id);
    }
  }

  void _onMessage(dynamic message) {
    if (_closed) return;
    if (message is SendPort) {
      if (!_ready.isCompleted) _ready.complete(message);
    } else if (message is (int, MobileTerminalHistoryPage)) {
      _pending.remove(message.$1)?.complete(message.$2);
    } else {
      // Do not surface the raw recording or worker exception to logs.
      _fail(StateError('Terminal history worker stopped'));
    }
  }

  void _fail(Object error) {
    if (!_ready.isCompleted) _ready.completeError(error);
    for (final pending in _pending.values) {
      if (!pending.isCompleted) pending.completeError(error);
    }
    _pending.clear();
    close();
  }

  void close() {
    if (_closed) return;
    _closed = true;
    _worker?.kill(priority: Isolate.immediate);
    _worker = null;
    _commands = null;
    for (final pending in _pending.values) {
      if (!pending.isCompleted) {
        pending.completeError(StateError('Terminal history projection closed'));
      }
    }
    _pending.clear();
    unawaited(_subscription.cancel());
    _responses.close();
  }
}

void _historyWorker((SendPort, TransferableTypedData, int, int) start) {
  final (reply, data, cols, rows) = start;
  // Replay at the snapshot geometry, not the phone's current viewport.
  // Bound retained cells independently of the recording byte length.
  final maxLines = math.max(
    rows,
    math.min(
      mobileTerminalScrollbackLines,
      MobileTerminalHistoryProjection.maxHistoryCells ~/ cols,
    ),
  );
  final terminal = Terminal(
    maxLines: maxLines,
    preserveOrphanCombiningMarks: true,
    allowITerm2ClipboardCapture: false,
    allowKittyClipboard: false,
    onClipboardStore: (_, _) {},
    onClipboardQuery: (_) => null,
    reflowWithHiddenCursor: true,
  );
  terminal.resize(cols, rows);
  terminal.write(
    const Utf8Decoder(allowMalformed: true)
        .convert(data.materialize().asUint8List()),
  );
  final commands = ReceivePort();
  reply.send(commands.sendPort);
  commands.listen((dynamic message) {
    if (message is! (int, int?, int)) return;
    final (id, before, limit) = message;
    reply.send((id, _historyPage(terminal, before, limit)));
  });
}

MobileTerminalHistoryPage _historyPage(
  Terminal terminal,
  int? before,
  int limit,
) {
  final buffer = terminal.buffer;
  final end = before ?? buffer.height;
  // Every page has a bounded number of cells as well as a row cap. For the
  // initial page allow at least the viewport, even at a very wide geometry.
  final cellRows = math.max(
    1,
    MobileTerminalHistoryProjection.maxPageCells ~/ terminal.viewWidth,
  );
  final boundedLimit = before == null
      ? math.max(terminal.viewHeight, math.min(limit, cellRows))
      : math.min(limit, cellRows);
  final start = math.max(0, end - boundedLimit);
  final page = <MobileTerminalHistoryRow>[];
  for (var i = start; i < end; i++) {
    final line = buffer.lines[i];
    final combining = <int, String>{};
    final underlineColors = <int, int>{};
    final hyperlinks = <int, String>{};
    for (var col = 0; col < line.length; col++) {
      final text = line.getCombiningCharacters(col);
      if (text != null) combining[col] = text;
      final color = line.getUnderlineColor(col);
      if (color != 0) underlineColors[col] = color;
      if (line.getHyperlinkId(col) != 0) {
        final link = terminal.hyperlinkAt(CellOffset(col, i));
        if (link != null) hyperlinks[col] = link;
      }
    }
    page.add(
      MobileTerminalHistoryRow(
        index: i,
        length: line.length,
        wrapped: line.isWrapped,
        cells: Uint32List.fromList(line.data),
        combining: combining,
        underlineColors: underlineColors,
        hyperlinks: hyperlinks,
      ),
    );
  }
  return MobileTerminalHistoryPage(
    start: start,
    end: end,
    totalRows: buffer.height,
    cols: terminal.viewWidth,
    viewportRows: terminal.viewHeight,
    alternateScreen: terminal.isUsingAltBuffer,
    cursorX: buffer.cursorX,
    cursorY: buffer.cursorY,
    rows: page,
  );
}
