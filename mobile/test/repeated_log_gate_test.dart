import 'package:alera_mobile/src/features/runtime/domain/repeated_log_gate.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('repeats within the window are counted and not written', () {
    var now = DateTime.utc(2027);
    final gate = RepeatedLogGate(now: () => now);
    expect(gate.admit('a'), 0);
    expect(gate.admit('a'), isNull);
    expect(gate.admit('a'), isNull);
    expect(gate.admit('b'), 0);
    now = now.add(const Duration(minutes: 1));
    expect(gate.admit('a'), 2);
  });
}
