import 'package:alera/src/features/account/domain/account_device.dart';
import 'package:alera/src/features/mobile_devices/domain/mobile_device.dart';
import 'package:alera/src/features/mobile_devices/domain/mobile_pairing_offer.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('mobile device rejects an empty required identifier', () {
    expect(
      () => MobileDevice.fromJson(<String, Object?>{
        'id': ' ',
        'displayName': 'Phone',
        'permission': 'fullControl',
        'pairedAt': '2026-07-17T00:00:00.000Z',
      }),
      throwsFormatException,
    );
  });

  test('mobile pairing offer rejects an empty required identifier', () {
    expect(
      () => MobilePairingOffer.fromJson(<String, Object?>{
        'id': '',
        'endpoint': 'ws://127.0.0.1:6768',
        'createdAt': '2026-07-17T00:00:00.000Z',
        'expiresAt': '2026-07-17T00:10:00.000Z',
      }),
      throwsFormatException,
    );
  });

  test('mobile device reads optional lastIp and tolerates legacy rows', () {
    final withIp = MobileDevice.fromJson(<String, Object?>{
      'id': 'phone-1',
      'displayName': 'Pixel 8',
      'permission': 'fullControl',
      'pairedAt': '2026-07-17T00:00:00.000Z',
      'lastSeenAt': '2026-07-18T00:00:00.000Z',
      'lastIp': '203.0.113.20',
    });
    expect(withIp.lastIp, '203.0.113.20');

    final legacy = MobileDevice.fromJson(<String, Object?>{
      'id': 'phone-2',
      'displayName': 'Old Phone',
      'permission': 'fullControl',
      'pairedAt': '2026-07-17T00:00:00.000Z',
    });
    expect(legacy.lastIp, isNull);
    expect(legacy.lastSeenAt, isNull);
  });

  test('account device reads login metadata and tolerates missing fields', () {
    final device = AccountDevice.fromRuntime(<String, Object?>{
      'kind': 'mobile',
      'id': 'web-1',
      'name': 'Chrome・Windows',
      'platform': 'web',
      'approved': false,
      'createdAt': '2026-12-30T01:00:00Z',
      'lastSeenAt': '2026-12-30T02:00:00Z',
      'lastIp': '198.51.100.7',
    });
    expect(device?.lastIp, '198.51.100.7');
    expect(device?.createdAt, DateTime.utc(2026, 12, 30, 1));
    expect(device?.lastSeenAt, DateTime.utc(2026, 12, 30, 2));

    final legacy = AccountDevice.fromRuntime(<String, Object?>{
      'kind': 'runtime',
      'id': 'host-1',
      'name': 'Office',
      'createdAt': 'not-a-date',
      'lastIp': '  ',
    });
    expect(legacy?.createdAt, isNull);
    expect(legacy?.lastSeenAt, isNull);
    expect(legacy?.lastIp, isNull);
  });
}
