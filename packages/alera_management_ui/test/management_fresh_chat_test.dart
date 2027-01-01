import 'package:alera_management/alera_management.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('reads what a Host says about a new conversation of the lead', () {
    expect(ManagementFreshChat.fromJson(null), isNull);
    final fresh = ManagementFreshChat.fromJson({
      'mode': 'remind',
      'compactions': 20,
      'growthPercent': 150,
      'fillPercent': 85,
      'count': 20,
      'due': {'kind': 'compactions', 'value': 20},
      'approved': true,
      'waitsFor': ['notFull'],
      'blockedNow': <String>[],
    })!;
    expect(fresh.dueKind, 'compactions');
    expect(fresh.approved, isTrue);
    expect(fresh.waitsFor, ['notFull']);
  });
}
