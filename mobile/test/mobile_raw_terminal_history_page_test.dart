import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_raw_terminal_history_page.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, Object?> reply({
  int start = 12,
  int end = 16,
  List<int> bytes = const [0, 27, 255, 128],
}) => {
  'workspaceId': 'workspace',
  'tabId': 'tab',
  'sessionId': 'session',
  'window': {
    'instanceId': 3,
    'startCursor': 0,
    'endCursor': 16,
    'cols': 80,
    'rows': 24,
  },
  'startCursor': start,
  'endCursor': end,
  'hasEarlier': start > 0,
  'encoding': 'rawPtyBytes',
  'dataBase64': base64.encode(bytes),
};

MobileRawTerminalHistoryPage parse(
  Map<String, Object?> response, {
  MobileRawTerminalHistoryWindow? window,
  int? before,
}) => MobileRawTerminalHistoryPage.fromReply(
  response,
  workspaceId: 'workspace',
  tabId: 'tab',
  sessionId: 'session',
  expectedWindow: window,
  beforeCursor: before,
  limitBytes: 4,
);

void main() {
  test('exact bounded byte page preserves partial VT and UTF-8 bytes', () {
    final latest = parse(reply());
    expect(latest.data, [0, 27, 255, 128]);
    expect(latest.hasEarlier, isTrue);
    final older = parse(
      reply(start: 8, end: 12),
      window: latest.window,
      before: latest.startCursor,
    );
    expect(older.endCursor, latest.startCursor);
    expect(older.window.matches(latest.window), isTrue);
    final oldest = parse(
      reply(start: 0, end: 2, bytes: [1, 2]),
      window: latest.window,
      before: 2,
    );
    expect(oldest.hasEarlier, isFalse);
    expect(() => latest.data[0] = 1, throwsUnsupportedError);
  });

  test('rejects wrong identity, range, encoding and length', () {
    for (final bad in <Map<String, Object?>>[
      {'workspaceId': 'other'},
      {'tabId': 'other'},
      {'sessionId': 'other'},
      {'encoding': 'screen'},
      {'startCursor': 11},
      {'endCursor': 17},
      {'hasEarlier': false},
      {
        'dataBase64': base64.encode([1, 2, 3]),
      },
      {'dataBase64': base64.encode(List.filled(1024, 1))},
      {'dataBase64': '!!!!!!!!'},
      {
        'window': {...(reply()['window'] as Map), 'instanceId': 0},
      },
      {
        'window': {...(reply()['window'] as Map), 'cols': 0},
      },
    ]) {
      expect(() => parse({...reply(), ...bad}), throwsFormatException);
    }
  });

  test('rejects stale window instead of combining different sessions', () {
    final latest = parse(reply());
    final older = reply(start: 8, end: 12);
    final changed = {
      ...(older['window'] as Map<String, Object?>),
      'instanceId': 4,
    };
    expect(
      () => parse(
        {...older, 'window': changed},
        window: latest.window,
        before: 12,
      ),
      throwsFormatException,
    );
    expect(
      () => parse(older, window: latest.window, before: 11),
      throwsFormatException,
    );
  });
}
