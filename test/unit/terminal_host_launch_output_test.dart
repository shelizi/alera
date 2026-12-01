import 'dart:convert';

import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_process_launcher.dart';
import 'package:alera/src/shared/infra/logging/log_redaction.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  tearDown(resetRegisteredLogSecrets);

  test('bootstrap output redacts tokens across stream chunks', () async {
    registerLogSecret('bootstrap-secret-token');
    final output = await captureRuntimeHostLaunchOutput(
      Stream<List<int>>.fromIterable([
        utf8.encode('failed bootstrap-secret-'),
        utf8.encode('token\r\nAuthorization: Bearer private-credential'),
      ]),
    );
    expect(output, contains('[redacted]'));
    expect(output, isNot(contains('bootstrap-secret-token')));
    expect(output, isNot(contains('private-credential')));
  });

  test('bootstrap output over the limit omits the entire prefix', () async {
    final output = await captureRuntimeHostLaunchOutput(
      Stream<List<int>>.fromIterable([
        utf8.encode('secret prefix'),
        utf8.encode('more bytes'),
      ]),
      maxBytes: 16,
    );
    expect(output, contains('output omitted'));
    expect(output, isNot(contains('secret prefix')));
  });

  test('malformed native output is tolerated', () async {
    final output = await captureRuntimeHostLaunchOutput(
      Stream<List<int>>.value([0xff, 0x61]),
    );
    expect(output, endsWith('a'));
  });
}
