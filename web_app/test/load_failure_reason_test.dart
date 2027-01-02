import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

void main() {
  // The notice is shown before the app starts, so it is plain JavaScript.
  test('a failed load says why in every language', () {
    final script = File('web/flutter_bootstrap.js').readAsStringSync();
    for (final reason in ['offline', 'signedOut', 'server', 'app', 'details']) {
      expect(
        RegExp('^ +$reason: ', multiLine: true).allMatches(script),
        hasLength(4),
        reason: reason,
      );
    }
    expect(script, contains('fail(error);'));
  });
}
