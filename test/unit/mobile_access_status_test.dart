import 'package:alera/src/features/mobile_devices/domain/mobile_access_status.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('lists the phones and skips what is not one', () {
    final phone = <String, Object?>{
      'id': 'phone-1',
      'displayName': 'Phone',
      'permission': 'full',
      'pairedAt': '2026-01-01T00:00:00Z',
    };
    final status = MobileAccessStatus.fromJson(<String, Object?>{
      'settings': <String, Object?>{
        'enabled': true,
        'bindHost': '0.0.0.0',
        'port': 47100,
      },
      'devices': <Object?>[phone, 'phone-2'],
      'connectedRelayDevices': <Object?>[7, phone],
    });
    expect(status.devices.single.displayName, 'Phone');
    expect(status.devices.single.isRevoked, isFalse);
    expect(status.connectedRelayDevices.single.id, 'phone-1');
  });
}
