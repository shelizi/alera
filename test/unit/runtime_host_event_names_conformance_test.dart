import 'dart:io';

import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_client_models.dart';
import 'package:flutter_test/flutter_test.dart';

/// Handled by the connection itself, for one terminal session.
const _sessionEvents = {'terminalDriverChanged', 'terminalPulseChanged'};

void main() {
  test('every Host event the app listens to is delivered to it', () {
    final name = RegExp("'([a-z][A-Za-z]*(?:Changed|SignInFailed))'");
    final missing = <String, String>{};
    for (final file in Directory('lib/src').listSync(recursive: true)) {
      if (file is! File || !file.path.endsWith('.dart')) continue;
      final text = file.readAsStringSync();
      if (!text.contains('runtimeEvents') && !text.contains('eventNames')) {
        continue;
      }
      for (final match in name.allMatches(text)) {
        final event = match.group(1)!;
        if (!runtimeHostEventNames.contains(event) &&
            !_sessionEvents.contains(event)) {
          missing[event] = file.path;
        }
      }
    }
    expect(missing, isEmpty);
  });
}
