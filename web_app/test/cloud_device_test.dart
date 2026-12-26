import 'package:alera_mobile/remote_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a browser is told apart from a phone', () {
    CloudDevice device(String? platform) => .fromJson({
      'id': 'device',
      'kind': 'mobile',
      'platform': ?platform,
      'name': 'Device',
      'lastSeenAt': '2026-12-27T00:00:00Z',
    });
    expect(device('web').isBrowser, isTrue);
    expect(device('phone').isBrowser, isFalse);
    // An older server does not send the platform.
    expect(device(null).isBrowser, isFalse);
  });
}
