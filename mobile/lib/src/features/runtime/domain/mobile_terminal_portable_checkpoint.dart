import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/foundation.dart' show compute;
import 'package:xterm2/core.dart';

import 'mobile_terminal_line_history.dart';

const _maxCompressedBytes = 1024 * 1024;
const _maxInflatedBytes = 8 * 1024 * 1024;

/// Authenticated, versioned portable state and immutable history identity.
/// Row cursors are distinct from PTY byte cursors. No ANSI is reconstructed
/// from these cells, and a page never changes the live parser's modes.
final class MobileTerminalPortableHistory
    implements MobileRemoteTerminalHistory {
  MobileTerminalPortableHistory._({
    required this.windowId,
    required this.instanceId,
    required this.cols,
    required this.rows,
    required this.beforeCursor,
    required this.totalRows,
    required this.endCursor,
    required Map<String, Object?> state,
    required Future<Map<String, Object?>> Function(String, int) read,
  }) : _state = state,
       _read = read;

  static Future<MobileTerminalPortableHistory> open(
    Map<String, Object?> raw, {
    required int? cols,
    required int? rows,
    required Object? outputCursor,
    int deltaBytes = 0,
    required Future<Map<String, Object?>> Function(String, int) read,
  }) async {
    final id = raw['windowId'];
    final instance = _integer(raw['instanceId'], 1, 9007199254740991);
    final start = _integer(raw['startCursor'], 0, 9007199254740991);
    final end = _integer(raw['endCursor'], start + 1, 9007199254740991);
    final total = _integer(raw['mainTotal'], 1, 40000);
    final before = _integer(raw['mainStart'], 1, total - 1);
    if (raw['version'] != terminalPortableCheckpointVersion ||
        id is! String ||
        id.isEmpty ||
        id.length > 128 ||
        cols == null ||
        cols < 1 ||
        cols > 240 ||
        rows == null ||
        rows < 1 ||
        rows > 120 ||
        raw['cols'] != cols ||
        raw['rows'] != rows ||
        outputCursor != end + deltaBytes ||
        deltaBytes < 0 ||
        deltaBytes > 128 * 1024 ||
        end - start > 10 * 1024 * 1024 ||
        total - before < rows ||
        total - before > 1024) {
      throw const FormatException('Invalid portable terminal window');
    }
    final frame = _checkedFrame(raw['frame']);
    final state = await compute(_validateInitial, (
      frame,
      cols,
      rows,
      before,
      total,
    ), debugLabel: 'mobile-terminal-checkpoint');
    return MobileTerminalPortableHistory._(
      windowId: id,
      instanceId: instance,
      cols: cols,
      rows: rows,
      beforeCursor: before,
      totalRows: total,
      endCursor: end,
      state: state,
      read: read,
    );
  }

  final String windowId;
  final int instanceId, cols, rows, beforeCursor, totalRows, endCursor;
  @override
  int get startCursor => 0;
  Map<String, Object?>? _state;
  final Future<Map<String, Object?>> Function(String, int) _read;

  Map<String, Object?> takeInitialState() {
    final state = _state;
    if (state == null)
      throw StateError('Portable terminal checkpoint already consumed');
    _state = null;
    return state;
  }

  @override
  Future<MobileTerminalPortablePage> previous(int before) async {
    if (before < 1 || before > beforeCursor)
      throw ArgumentError('Invalid portable row cursor');
    final reply = await _read(windowId, before);
    final start = _integer(reply['startRow'], 0, before - 1);
    if (reply['encoding'] != 'portableCellsV1' ||
        reply['version'] != terminalPortableCheckpointVersion ||
        reply['windowId'] != windowId ||
        reply['instanceId'] != instanceId ||
        reply['mainStart'] != beforeCursor ||
        reply['mainTotal'] != totalRows ||
        reply['endRow'] != before ||
        before - start > 500 ||
        reply['hasEarlier'] != (start > 0)) {
      throw const FormatException('Invalid portable terminal page identity');
    }
    final lines = await compute(_decodePage, (
      _checkedFrame(reply['frame']),
      start,
      before,
    ), debugLabel: 'mobile-terminal-checkpoint-page');
    return MobileTerminalPortablePage._(this, start, before, lines);
  }
}

final class MobileTerminalPortablePage implements MobileRemoteTerminalPage {
  MobileTerminalPortablePage._(
    this.source,
    this.startCursor,
    this.endCursor,
    this.lines,
  );
  final MobileTerminalPortableHistory source;
  final int startCursor, endCursor;
  final List<BufferLine> lines;
  @override
  int get rowCount => endCursor - startCursor;
}

int _integer(Object? value, int min, int max) {
  if (value is! int || value < min || value > max)
    throw const FormatException('Invalid checkpoint integer');
  return value;
}

String _checkedFrame(Object? value) {
  if (value is! String ||
      value.isEmpty ||
      value.length > ((_maxCompressedBytes + 2) ~/ 3) * 4) {
    throw const FormatException('Oversized terminal checkpoint');
  }
  return value;
}

class _BoundedInflation implements Sink<List<int>> {
  final bytes = BytesBuilder(copy: false);
  @override
  void add(List<int> data) {
    if (bytes.length + data.length > _maxInflatedBytes) {
      throw const FormatException(
        'Inflated terminal checkpoint exceeds budget',
      );
    }
    bytes.add(data);
  }

  @override
  void close() {}
}

Map<String, Object?> _inflate(String frame) {
  final compressed = base64.decode(frame);
  if (compressed.length > _maxCompressedBytes)
    throw const FormatException('Oversized compressed checkpoint');
  final sink = _BoundedInflation();
  final decoder = zlib.decoder.startChunkedConversion(sink);
  decoder.add(compressed);
  decoder.close();
  final parsed = jsonDecode(utf8.decode(sink.bytes.takeBytes()));
  if (parsed is! Map<String, Object?>)
    throw const FormatException('Invalid terminal checkpoint frame');
  return parsed;
}

Map<String, Object?> _validateInitial((String, int, int, int, int) request) {
  final (frame, cols, rows, before, total) = request;
  final state = _inflate(frame);
  if (state['mainStart'] != before || state['mainTotal'] != total) {
    throw const FormatException('Terminal checkpoint row identity mismatch');
  }
  final terminal = Terminal(
    maxLines: 40000,
    preserveOrphanCombiningMarks: true,
    reflowWithHiddenCursor: true,
    allowITerm2ClipboardCapture: false,
    allowKittyClipboard: false,
  );
  try {
    terminal.restorePortableCheckpoint(state);
    if (terminal.viewWidth != cols || terminal.viewHeight != rows) {
      throw const FormatException('Terminal checkpoint geometry mismatch');
    }
    return state;
  } finally {
    terminal.dispose();
  }
}

List<BufferLine> _decodePage((String, int, int) request) {
  final (frame, start, end) = request;
  final page = _inflate(frame);
  if (page['version'] != terminalPortableCheckpointVersion ||
      page['start'] != start ||
      page['end'] != end) {
    throw const FormatException('Terminal page frame identity mismatch');
  }
  final lines = decodePortableCheckpointRows(page['rows']);
  if (lines.length != end - start || (start > 0 && lines.first.isWrapped)) {
    throw const FormatException('Invalid portable terminal page rows');
  }
  return lines;
}
