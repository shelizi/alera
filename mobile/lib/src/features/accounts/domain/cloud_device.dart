/// One device of the account on a self-hosted server: a Host, phone or browser.
class const CloudDevice({
  required final String id,
  required final bool isHost,

  /// A browser shares the server's `mobile` kind with phones.
  final bool isBrowser = false,
  required final String name,
  required final bool approved,
  required final bool online,
  final DateTime? createdAt,
  final DateTime? lastSeenAt,
  final String? lastIp,

  /// Missing until the device has registered its relay key.
  final String? publicKey,
}) {
  String get kind => isHost ? 'runtime' : 'mobile';

  factory fromJson(Map<String, Object?> json) => CloudDevice(
    id: json['id']! as String,
    isHost: json['kind'] == 'runtime',
    isBrowser: json['platform'] == 'web',
    name: json['name']! as String,
    approved: json['approved'] == true,
    online: json['online'] == true,
    createdAt: _parseTimestamp(json['createdAt']),
    lastSeenAt: _parseTimestamp(json['lastSeenAt']),
    lastIp: _parseOptionalText(json['lastIp']),
    publicKey: json['publicKey'] as String?,
  );
}

DateTime? _parseTimestamp(Object? value) {
  if (value is! String || value.trim().isEmpty) return null;
  return DateTime.tryParse(value)?.toUtc();
}

String? _parseOptionalText(Object? value) {
  if (value is! String) return null;
  final trimmed = value.trim();
  return trimmed.isEmpty ? null : trimmed;
}

/// Only the desktop app approves devices.
enum CloudDeviceAction { disable, rename, remove }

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
