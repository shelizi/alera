import 'package:alera_management/alera_management.dart';
import 'package:test/test.dart';

void main() {
  test('reads how reports wait and how often the lead was woken', () {
    final delay = ManagementReportDelay.fromJson({
      'combineReports': true,
      'mergeMinutes': 5,
      'reportCount': 3,
      'todoNow': false,
    });
    expect(delay?.mergeMinutes, 5);
    expect(delay?.todoNow, isFalse);
    expect(ManagementReportDelay.fromJson(null), isNull);

    final today = ManagementWakeDay.today([
      {
        'day': '2027-01-02',
        'count': 2,
        'reasons': {'merged': 2},
      },
    ]);
    expect(today?.count, 2);
    expect(today?.reasons, {'merged': 2});
    expect(ManagementWakeDay.today(const []), isNull);
  });
}
