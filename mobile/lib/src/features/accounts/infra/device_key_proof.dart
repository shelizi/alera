import 'dart:convert';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/infra/relay_crypto.dart';
import 'package:cryptography/cryptography.dart';

/// Proves possession of [identity] to the server that issued [challengeKey]
/// and binds the proof to [fields]. Mirrors `cloud/src/relay/devices.rs`.
Future<String> deviceKeyProof({
  required RelayIdentityKeyPair identity,
  required String challengeKey,
  required List<String> fields,
}) async {
  final serverKey = base64Url.decode(base64Url.normalize(challengeKey));
  final algorithm = X25519();
  final shared = await (await algorithm.sharedSecretKey(
    keyPair: await algorithm.newKeyPairFromSeed(identity.privateBytes),
    remotePublicKey: SimplePublicKey(serverKey, type: .x25519),
  )).extractBytes();
  if (shared.every((byte) => byte == 0)) {
    throw const RelayCryptoException('The server sent an invalid key.');
  }
  final key = await Sha256().hash([
    ...utf8.encode('alera-device-proof-v1'),
    ...shared,
    ...serverKey,
    ...identity.publicBytes,
  ]);
  final message = BytesBuilder();
  for (final field in fields) {
    final bytes = utf8.encode(field);
    message
      ..add((ByteData(4)..setUint32(0, bytes.length)).buffer.asUint8List())
      ..add(bytes);
  }
  final mac = await Hmac.sha256().calculateMac(
    message.takeBytes(),
    secretKey: SecretKey(key.bytes),
  );
  return base64UrlNoPadding(mac.bytes);
}
