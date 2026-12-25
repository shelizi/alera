/// One device of the account on a self-hosted server: a Host, phone or browser.
class const CloudDevice({
  required final String id,
  required final bool isHost,
  required final String name,
  required final bool approved,
  required final bool online,
  required final DateTime lastSeenAt,

  /// Missing until the device has registered its relay key.
  final String? publicKey,
}) {
  String get kind => isHost ? 'runtime' : 'mobile';

  factory fromJson(Map<String, Object?> json) => CloudDevice(
    id: json['id']! as String,
    isHost: json['kind'] == 'runtime',
    name: json['name']! as String,
    approved: json['approved'] == true,
    online: json['online'] == true,
    lastSeenAt: DateTime.parse(json['lastSeenAt']! as String).toUtc(),
    publicKey: json['publicKey'] as String?,
  );
}

enum CloudDeviceAction { approve, disable, rename, remove }

/// A one-use key the server made for proving who asks for one device change.
class const CloudDeviceChallenge({
  required final String id,
  required final String publicKey,
}) {
  factory fromJson(Map<String, Object?> json) => CloudDeviceChallenge(
    id: json['challengeId']! as String,
    publicKey: json['publicKey']! as String,
  );
}
