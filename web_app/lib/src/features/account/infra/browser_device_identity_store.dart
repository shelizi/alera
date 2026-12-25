import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:crypto/crypto.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:uuid/uuid.dart';

/// The relay identity of this browser. Its key is approved once.
class const BrowserDeviceIdentity({
  required final String deviceId,
  required final RelayIdentityKeyPair keyPair,
}) {
  /// Matches `keyFingerprintSha256` in the private server's device list.
  String get fingerprint => keyFingerprint(keyPair.publicBytes);
}

String keyFingerprint(List<int> publicKey) =>
    sha256.convert(publicKey).toString();

abstract interface class DeviceIdentityStore {
  Future<BrowserDeviceIdentity> loadOrCreate();

  /// Discards the current identity, which then needs approval again.
  Future<BrowserDeviceIdentity> replace();
}

/// Keeps the identity in this browser's local storage, so script running on
/// this origin could read it. The key grants nothing without a signed-in
/// session, which is kept separately and only for the life of a tab. See `web_app/readme.md`.
class BrowserDeviceIdentityStore implements DeviceIdentityStore {
  static const _key = 'alera.web.deviceIdentity.v1';

  @override
  Future<BrowserDeviceIdentity> loadOrCreate() async {
    final preferences = SharedPreferencesAsync();
    final saved = await preferences.getString(_key);
    if (saved != null) {
      try {
        final json = jsonDecode(saved) as Map<String, Object?>;
        return BrowserDeviceIdentity(
          deviceId: json['deviceId']! as String,
          keyPair: await RelayIdentityKeyPair.fromPrivate(
            base64Url.decode(json['privateKey']! as String),
          ),
        );
      } on Object {
        // A damaged record becomes a new device, which needs new approval.
      }
    }
    return replace();
  }

  @override
  Future<BrowserDeviceIdentity> replace() async {
    final preferences = SharedPreferencesAsync();
    final identity = BrowserDeviceIdentity(
      deviceId: const Uuid().v4(),
      keyPair: await RelayIdentityKeyPair.generate(),
    );
    await preferences.setString(
      _key,
      jsonEncode(<String, String>{
        'deviceId': identity.deviceId,
        'privateKey': base64Url.encode(identity.keyPair.privateBytes),
      }),
    );
    return identity;
  }
}
