import 'package:alera_mobile/remote_client.dart';
import 'package:crypto/crypto.dart';

/// The relay identity of this browser. Its key is approved once.
class const BrowserDeviceIdentity({
  required final String deviceId,
  required final RelayIdentity key,
}) {
  /// Matches `keyFingerprintSha256` in the private server's device list.
  String get fingerprint => keyFingerprint(key.publicBytes);
}

String keyFingerprint(List<int> publicKey) =>
    sha256.convert(publicKey).toString();

abstract interface class DeviceIdentityStore {
  Future<BrowserDeviceIdentity> loadOrCreate();

  /// Discards the current identity, which then needs approval again.
  Future<BrowserDeviceIdentity> replace();
}
