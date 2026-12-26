import 'package:flutter_test/flutter_test.dart';

import '../../tool/quality/runtime_host_version_guard.dart';

void main() {
  test('only a higher version counts as raised', () {
    expect(isHigherHostVersion('1.0.1', '1.0.0'), isTrue);
    expect(isHigherHostVersion('1.10.0', '1.9.9'), isTrue);
    expect(isHigherHostVersion('2.0.0', '1.99.0'), isTrue);
    expect(isHigherHostVersion('1.0.0', '1.0.0'), isFalse);
    expect(isHigherHostVersion('1.0.9', '1.1.0'), isFalse);
  });

  test('tests do not need a new version', () {
    const source = 'rust/alera-cli/src/terminal_host/server';
    expect(shipsInRuntimeHost('$source/room_lead.rs'), isTrue);
    expect(shipsInRuntimeHost('$source/latest_state.rs'), isTrue);
    expect(shipsInRuntimeHost('$source/room_lead_tests.rs'), isFalse);
    expect(shipsInRuntimeHost('$source/wire_tests_hello.rs'), isFalse);
    expect(shipsInRuntimeHost('$source/lifecycle/tests.rs'), isFalse);
    expect(shipsInRuntimeHost(''), isFalse);
  });
}
