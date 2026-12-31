import 'dart:convert';

import 'package:alera_shared/log_record_formatter.dart';
import 'package:alera_shared/log_redaction.dart';
import 'package:test/test.dart';

void main() {
  setUp(resetRegisteredLogSecrets);
  tearDown(resetRegisteredLogSecrets);

  test('emits the shared JSON Lines schema', () {
    final line = formatLogRecordLine(
      timestamp: DateTime.utc(2026, 7, 28, 10, 30),
      level: 'WARNING',
      source: 'app',
      logger: 'AppWindowBootstrap',
      message: 'database unavailable',
    );

    final record = jsonDecode(line) as Map<String, Object?>;
    expect(record['ts'], '2026-07-28T10:30:00.000Z');
    expect(record['level'], 'WARNING');
    expect(record['source'], 'app');
    expect(record['logger'], 'AppWindowBootstrap');
    expect(record['msg'], 'database unavailable');
    expect(record.containsKey('error'), isFalse);
    expect(record.containsKey('stack'), isFalse);
  });

  test('redacts the message, error, and stack trace', () {
    registerLogSecret('formatter-secret-token');
    final line = formatLogRecordLine(
      timestamp: DateTime.utc(2026, 7, 28),
      level: 'SEVERE',
      source: 'app',
      logger: 'Test',
      message: 'attach failed for formatter-secret-token',
      error: 'token=formatter-secret-token',
      stackTrace: StackTrace.fromString('at formatter-secret-token'),
    );

    expect(line, isNot(contains('formatter-secret-token')));
    final record = jsonDecode(line) as Map<String, Object?>;
    expect(record['error'], contains(kRedactedPlaceholder));
    expect(record['stack'], contains(kRedactedPlaceholder));
  });
}
