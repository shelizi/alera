import 'package:alera_mobile/src/features/accounts/infra/device_key_proof.dart';
import 'package:alera_mobile/src/features/runtime/infra/relay_crypto.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  // `cloud/src/relay/devices.rs` pins the same bytes.
  test('the proof matches the fixed vector shared with the server', () async {
    final challenge = await RelayIdentityKeyPair.fromPrivate(.filled(32, 2));
    expect(
      await deviceKeyProof(
        identity: await RelayIdentityKeyPair.fromPrivate(.filled(32, 1)),
        challengeKey: base64UrlNoPadding(challenge.publicBytes),
        fields: [
          'challenge',
          'account',
          'browser',
          'rename',
          'mobile',
          'phone',
          '手機',
        ],
      ),
      'NQzqiWMZPEf_DESggT1OARHfjT2MlYccIULauuQM_rQ',
    );
  });
}
