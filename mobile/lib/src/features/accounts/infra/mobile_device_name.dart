import 'dart:io' show Platform;

import 'package:flutter/services.dart';

const mobileDeviceInfoChannel = MethodChannel('dev.leynier.alera/device_info');
const defaultMobileDeviceName = 'Alera Mobile';
const _maxDeviceNameLength = 64;

/// Normalizes a native device model string into the cloud display-name budget.
String formatMobileDeviceName(String? raw) {
  if (raw == null) return defaultMobileDeviceName;
  final cleaned = raw
      .replaceAll(RegExp(r'[\x00-\x1f\x7f]'), ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  if (cleaned.isEmpty) return defaultMobileDeviceName;
  if (cleaned.length <= _maxDeviceNameLength) return cleaned;
  return cleaned.substring(0, _maxDeviceNameLength).trimRight();
}

/// Reads the hardware model from the platform channel, falling back cleanly
/// when unavailable (for example in unit tests or unsupported targets).
Future<String> readMobileDeviceName({
  MethodChannel channel = mobileDeviceInfoChannel,
}) async {
  if (!Platform.isAndroid && !Platform.isIOS) {
    return defaultMobileDeviceName;
  }
  try {
    final raw = await channel.invokeMethod<String>('getDeviceModel');
    return formatMobileDeviceName(raw);
  } on Object {
    return defaultMobileDeviceName;
  }
}
