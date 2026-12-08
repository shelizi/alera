import 'dart:convert';
import 'dart:typed_data';

/// A Host-certified line-isolated recording. Unlike a raw PTY page, each
/// older page ends at CRLF with default rendition and no pending VT state.
/// This transport is negotiated separately from arbitrary raw history.
abstract interface class MobileRemoteTerminalHistory {
  int get startCursor;
  int get beforeCursor;
  int get cols;
  Future<MobileRemoteTerminalPage> previous(int before);
}

abstract interface class MobileRemoteTerminalPage {
  MobileRemoteTerminalHistory get source;
  int get startCursor;
  int get endCursor;
  int get rowCount;
}

final class MobileTerminalLineHistory implements MobileRemoteTerminalHistory {
  MobileTerminalLineHistory._(this.window, this.beforeCursor, this._read);

  factory MobileTerminalLineHistory.fromReply(
    Map<String, Object?> raw, {
    required List<int> snapshot,
    required int? cols,
    required int? rows,
    required Future<Map<String, Object?>> Function(
      Map<String, Object?> window,
      int before,
    )
    read,
  }) {
    final instance = _number(raw, 'instanceId');
    final start = _number(raw, 'startCursor');
    final end = _number(raw, 'endCursor');
    final before = _number(raw, 'beforeCursor');
    if (instance < 1 ||
        start >= before ||
        before >= end ||
        end - before != snapshot.length ||
        end - start > 10 * 1024 * 1024 ||
        snapshot.length > 128 * 1024 ||
        cols == null ||
        cols < 20 ||
        cols > 240 ||
        rows == null ||
        rows < 1 ||
        rows > 120 ||
        raw['cols'] != cols ||
        raw['rows'] != rows) {
      throw const FormatException('Invalid terminal line checkpoint');
    }
    final count = _certify(snapshot, cols, completeLines: false);
    // At least a whole screen follows the independent restart point.
    if (count < rows + 1) {
      throw const FormatException('Incomplete terminal line checkpoint');
    }
    return MobileTerminalLineHistory._(
      Map<String, Object?>.unmodifiable({
        'instanceId': instance,
        'startCursor': start,
        'endCursor': end,
        'beforeCursor': before,
        'cols': cols,
        'rows': rows,
      }),
      before,
      read,
    );
  }

  final Map<String, Object?> window;
  @override
  final int beforeCursor;
  final Future<Map<String, Object?>> Function(Map<String, Object?>, int) _read;
  @override
  int get startCursor => window['startCursor'] as int;
  @override
  int get cols => window['cols'] as int;

  @override
  Future<MobileTerminalLinePage> previous(int before) async {
    if (before <= startCursor || before > beforeCursor) {
      throw ArgumentError('Invalid line-history cursor');
    }
    final reply = await _read(window, before);
    final returned = reply['window'];
    final start = _number(reply, 'startCursor');
    final count = _number(reply, 'rowCount');
    final encoded = reply['dataBase64'];
    final length = before - start;
    if (returned is! Map<String, Object?> ||
        window.entries.any((entry) => returned[entry.key] != entry.value) ||
        reply['encoding'] != 'isolatedLinesV1' ||
        reply['endCursor'] != before ||
        start < startCursor ||
        length < 1 ||
        length > 128 * 1024 ||
        count < 1 ||
        count > 500 ||
        reply['hasEarlier'] != (start > startCursor) ||
        encoded is! String ||
        encoded.length != ((length + 2) ~/ 3) * 4) {
      throw const FormatException('Invalid terminal line-history page');
    }
    final data = base64.decode(encoded);
    if (data.length != length ||
        _certify(data, cols, completeLines: true) != count) {
      throw const FormatException('Invalid terminal line-history content');
    }
    return MobileTerminalLinePage._(this, start, before, count, data);
  }
}

final class MobileTerminalLinePage implements MobileRemoteTerminalPage {
  MobileTerminalLinePage._(
    this.source,
    this.startCursor,
    this.endCursor,
    this.rowCount,
    Uint8List bytes,
  ) : bytes = bytes.asUnmodifiableView();
  @override
  final MobileTerminalLineHistory source;
  @override
  final int startCursor, endCursor, rowCount;
  final Uint8List bytes;
}

int _number(Map<String, Object?> raw, String name) {
  final value = raw[name];
  if (value is! int || value < 0 || value > 9007199254740991) {
    throw const FormatException('Invalid terminal line cursor');
  }
  return value;
}

// Keep this grammar in lockstep with the Host certificate. Validate before
// parsing any page, including a malformed or unexpected authenticated reply.
int _certify(List<int> data, int cols, {required bool completeLines}) {
  var lines = 0, width = 0, state = 0;
  var styled = false;
  final sgr = <int>[];
  for (final byte in data) {
    switch (state) {
      case 0:
        if (byte >= 32 && byte <= 126) {
          if (++width >= cols) {
            throw const FormatException('Wrapped line checkpoint');
          }
        } else if (byte == 13 && !styled) {
          state = 1;
        } else if (byte == 27) {
          state = 2;
        } else {
          throw const FormatException('Non-isolated terminal line');
        }
      case 1:
        if (byte != 10) throw const FormatException('Invalid CRLF');
        lines++;
        width = 0;
        state = 0;
      case 2:
        if (byte != 91) {
          throw const FormatException('Unsupported VT checkpoint');
        }
        sgr.clear();
        state = 3;
      case 3:
        if ((byte >= 48 && byte <= 57) || byte == 59) {
          if (sgr.length >= 64) throw const FormatException('Oversized SGR');
          sgr.add(byte);
        } else if (byte == 109) {
          final text = ascii.decode(sgr);
          if (text.isNotEmpty &&
              text
                  .split(';')
                  .any(
                    (p) =>
                        p.isEmpty ||
                        p.length > 3 ||
                        (int.tryParse(p) ?? 256) > 255,
                  )) {
            throw const FormatException('Invalid SGR checkpoint');
          }
          styled = text.isNotEmpty && text != '0';
          state = 0;
        } else {
          throw const FormatException('Unsupported VT checkpoint');
        }
    }
  }
  if (state != 0 ||
      (completeLines && (data.isEmpty || data.last != 10 || styled))) {
    throw const FormatException('Incomplete VT checkpoint');
  }
  return lines;
}
