import 'package:alera_mobile/src/features/accounts/domain/cloud_device.dart';
import 'package:alera_mobile/src/features/accounts/infra/mobile_device_name.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('formatMobileDeviceName normalizes models and falls back safely', () {
    expect(formatMobileDeviceName('Google Pixel 8 Pro'), 'Google Pixel 8 Pro');
    expect(formatMobileDeviceName('  iPhone16,1\n '), 'iPhone16,1');
    expect(formatMobileDeviceName(null), defaultMobileDeviceName);
    expect(formatMobileDeviceName('   '), defaultMobileDeviceName);
    expect(formatMobileDeviceName('A' * 80).length, 64);
  });

  test('CloudDevice.fromJson reads new login info and legacy payloads', () {
    final full = CloudDevice.fromJson(<String, Object?>{
      'id': 'web-1',
      'kind': 'mobile',
      'platform': 'web',
      'name': 'Chrome・Windows',
      'approved': false,
      'online': false,
      'createdAt': '2026-12-30T01:00:00Z',
      'lastSeenAt': '2026-12-30T02:00:00Z',
      'lastIp': '203.0.113.55',
    });
    expect(full.isBrowser, isTrue);
    expect(full.createdAt, DateTime.utc(2026, 12, 30, 1));
    expect(full.lastSeenAt, DateTime.utc(2026, 12, 30, 2));
    expect(full.lastIp, '203.0.113.55');

    final legacy = CloudDevice.fromJson(<String, Object?>{
      'id': 'phone-1',
      'kind': 'mobile',
      'name': 'Alera Mobile',
      'approved': true,
      'online': false,
      'lastIp': '   ',
    });
    expect(legacy.createdAt, isNull);
    expect(legacy.lastSeenAt, isNull);
    expect(legacy.lastIp, isNull);
  });
}
