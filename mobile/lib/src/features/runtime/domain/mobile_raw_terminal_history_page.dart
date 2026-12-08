import 'dart:convert';
import 'dart:math' as math;
import 'dart:typed_data';

/// Immutable identity of an exact range of one Host PTY recording.
/// These are byte cursors, not line indexes or terminal checkpoints.
final class MobileRawTerminalHistoryWindow {
  const MobileRawTerminalHistoryWindow._({
    required this.instanceId,
    required this.startCursor,
    required this.endCursor,
    required this.cols,
    required this.rows,
  });

  factory MobileRawTerminalHistoryWindow.fromJson(Map<String, Object?> json) {
    final instanceId = _integer(json, 'instanceId', minimum: 1);
    final start = _integer(json, 'startCursor');
    final end = _integer(json, 'endCursor', minimum: start);
    return MobileRawTerminalHistoryWindow._(
      instanceId: instanceId,
      startCursor: start,
      endCursor: end,
      cols: _integer(json, 'cols', minimum: 1, maximum: 65535),
      rows: _integer(json, 'rows', minimum: 1, maximum: 65535),
    );
  }

  final int instanceId;
  final int startCursor;
  final int endCursor;
  final int cols;
  final int rows;

  Map<String, Object?> toJson() => {
    'instanceId': instanceId,
    'startCursor': startCursor,
    'endCursor': endCursor,
    'cols': cols,
    'rows': rows,
  };

  bool matches(MobileRawTerminalHistoryWindow other) =>
      instanceId == other.instanceId &&
      startCursor == other.startCursor &&
      endCursor == other.endCursor &&
      cols == other.cols &&
      rows == other.rows;
}

/// One bounded chunk of raw bytes. A caller may assemble chunks in
/// chronological order for replay, but must never parse a suffix by itself
/// as though it were the live emulator's complete state.
final class MobileRawTerminalHistoryPage {
  MobileRawTerminalHistoryPage._({
    required this.workspaceId,
    required this.tabId,
    required this.sessionId,
    required this.window,
    required this.startCursor,
    required this.endCursor,
    required this.connectionScope,
    required Uint8List data,
  }) : data = data.asUnmodifiableView();

  static const defaultPageBytes = 64 * 1024;
  static const maxPageBytes = 128 * 1024;

  factory MobileRawTerminalHistoryPage.fromReply(
    Map<String, Object?> json, {
    required String workspaceId,
    required String tabId,
    required String sessionId,
    MobileRawTerminalHistoryWindow? expectedWindow,
    int? beforeCursor,
    int limitBytes = defaultPageBytes,
    Object? connectionScope,
  }) {
    if (limitBytes < 1 ||
        limitBytes > maxPageBytes ||
        (expectedWindow == null) != (beforeCursor == null)) {
      throw ArgumentError('Invalid terminal history request');
    }
    final rawWindow = json['window'];
    if (json['workspaceId'] != workspaceId ||
        json['tabId'] != tabId ||
        json['sessionId'] != sessionId ||
        json['encoding'] != 'rawPtyBytes' ||
        rawWindow is! Map<String, Object?>) {
      throw const FormatException('Invalid terminal history identity');
    }
    final window = MobileRawTerminalHistoryWindow.fromJson(rawWindow);
    if (expectedWindow != null && !expectedWindow.matches(window)) {
      throw const FormatException('Terminal history window changed');
    }
    final end = beforeCursor ?? window.endCursor;
    if (end < window.startCursor || end > window.endCursor) {
      throw const FormatException('Terminal history cursor outside window');
    }
    final start = math.max(window.startCursor, end - limitBytes);
    final length = end - start;
    final encoded = json['dataBase64'];
    if (json['startCursor'] != start ||
        json['endCursor'] != end ||
        json['hasEarlier'] != (start > window.startCursor) ||
        encoded is! String ||
        encoded.length != ((length + 2) ~/ 3) * 4) {
      throw const FormatException('Invalid terminal history range');
    }
    final data = base64.decode(encoded);
    if (data.length != length) {
      throw const FormatException('Invalid terminal history byte length');
    }
    return MobileRawTerminalHistoryPage._(
      workspaceId: workspaceId,
      tabId: tabId,
      sessionId: sessionId,
      window: window,
      startCursor: start,
      endCursor: end,
      data: data,
      connectionScope: connectionScope,
    );
  }

  final String workspaceId;
  final String tabId;
  final String sessionId;
  final MobileRawTerminalHistoryWindow window;
  final int startCursor;
  final int endCursor;
  final Uint8List data;

  /// Local-only provenance; never sent to the Host.
  final Object? connectionScope;
  bool get hasEarlier => startCursor > window.startCursor;
}

int _integer(
  Map<String, Object?> json,
  String key, {
  int minimum = 0,
  int maximum = 9007199254740991,
}) {
  final value = json[key];
  if (value is! int || value < minimum || value > maximum) {
    throw const FormatException('Invalid terminal history cursor or geometry');
  }
  return value;
}
