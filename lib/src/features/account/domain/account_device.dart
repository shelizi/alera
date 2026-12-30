enum AccountDevicePlatform(final String label) {
  desktop('Desktop'),
  web('Browser'),
  phone('Phone');

  static AccountDevicePlatform fromRuntime(
    Object? value, {
    required bool host,
  }) {
    if (host) return desktop;
    return value == 'web' ? web : phone;
  }
}

enum AccountDeviceAction { approve, disable, remove }

final class const AccountDevice({
  required final String kind,
  required final String id,
  required final String name,
  required final AccountDevicePlatform platform,
  required final bool approved,
  required final bool online,
  final DateTime? createdAt,
  final DateTime? lastSeenAt,
  final String? lastIp,
  final String? publicKey,
  final String? fingerprint,
}) {
  static AccountDevice? fromRuntime(Map<String, Object?> json) {
    final kind = json['kind'];
    final id = json['id'];
    if (kind is! String || id is! String) return null;
    return AccountDevice(
      kind: kind,
      id: id,
      name: json['name'] as String? ?? id,
      platform: .fromRuntime(json['platform'], host: kind == 'runtime'),
      approved: json['approved'] == true,
      online: json['online'] == true,
      createdAt: _parseOptionalTimestamp(json['createdAt']),
      lastSeenAt: _parseOptionalTimestamp(json['lastSeenAt']),
      lastIp: _parseOptionalText(json['lastIp']),
      publicKey: json['publicKey'] as String?,
      fingerprint: json['fingerprint'] as String?,
    );
  }

  /// A device registers its key while signing in, and only then can be reviewed.
  bool get awaitsApproval =>
      !approved && publicKey != null && fingerprint != null;
}

DateTime? _parseOptionalTimestamp(Object? value) {
  if (value is! String || value.trim().isEmpty) return null;
  return DateTime.tryParse(value)?.toUtc();
}

String? _parseOptionalText(Object? value) {
  if (value is! String) return null;
  final trimmed = value.trim();
  return trimmed.isEmpty ? null : trimmed;
}

String formatAccountDeviceTimestamp(DateTime value) {
  final local = value.toLocal();
  final date =
      '${local.year}-${local.month.toString().padLeft(2, '0')}-'
      '${local.day.toString().padLeft(2, '0')}';
  final time =
      '${local.hour.toString().padLeft(2, '0')}:'
      '${local.minute.toString().padLeft(2, '0')}';
  return '$date $time';
}

final class const AccountDeviceReport({
  /// False while this desktop itself waits for approval.
  required final bool approved,
  required final String runtimeId,
  required final String fingerprint,
  required final List<AccountDevice> devices,
}) {
  factory fromRuntime(Map<String, Object?> json) {
    final devices = json['devices'];
    return AccountDeviceReport(
      approved: json['approved'] == true,
      runtimeId: json['runtimeId'] as String? ?? '',
      fingerprint: json['fingerprint'] as String? ?? '',
      devices: List.unmodifiable(<AccountDevice>[
        if (devices is List)
          for (final value in devices)
            if (value is Map)
              ?AccountDevice.fromRuntime(Map<String, Object?>.from(value)),
      ]),
    );
  }

  bool isThisDesktop(AccountDevice device) =>
      device.platform == .desktop && device.id == runtimeId;
}
