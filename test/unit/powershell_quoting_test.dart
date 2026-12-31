import 'package:alera_shared/powershell_quoting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('doubles every single quote of PowerShell and keeps it', () {
    for (final quote in const ["'", '\u2018', '\u2019', '\u201A', '\u201B']) {
      expect(
        powerShellSingleQuoted('a$quote; calc #'),
        "'a$quote$quote; calc #'",
      );
    }
    expect(
      powerShellSingleQuoted('\u201Cx\u201D `n "'),
      "'\u201Cx\u201D `n \"'",
    );
  });
}
