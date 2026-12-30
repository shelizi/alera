const defaultWebDeviceName = 'Alera Web';
const _maxDeviceNameLength = 64;

/// Formats a browser user agent into a short label such as "Chrome・Windows".
String formatBrowserDeviceName(String? userAgent, {String? platform}) {
  final ua = (userAgent ?? '').trim();
  final plat = (platform ?? '').trim();
  if (ua.isEmpty && plat.isEmpty) return defaultWebDeviceName;
  final browser = _detectBrowser(ua);
  final os = _detectOs(ua, plat);
  final raw = switch ((browser, os)) {
    (final b?, final o?) => '$b・$o',
    (final b?, null) => b,
    (null, final o?) => o,
    _ => defaultWebDeviceName,
  };
  final cleaned = raw
      .replaceAll(RegExp(r'[\x00-\x1f\x7f]'), ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  if (cleaned.isEmpty) return defaultWebDeviceName;
  if (cleaned.length <= _maxDeviceNameLength) return cleaned;
  return cleaned.substring(0, _maxDeviceNameLength).trimRight();
}

String? _detectBrowser(String ua) {
  if (ua.isEmpty) return null;
  if (RegExp(r'Edg(A|iOS)?/').hasMatch(ua)) return 'Edge';
  if (RegExp(r'(OPR|Opera)/').hasMatch(ua)) return 'Opera';
  if (RegExp(r'(Firefox|FxiOS)/').hasMatch(ua)) return 'Firefox';
  if (RegExp(r'(Chrome|CriOS)/').hasMatch(ua)) return 'Chrome';
  if (ua.contains('Safari/')) return 'Safari';
  return null;
}

String? _detectOs(String ua, String platform) {
  // Check mobile identifiers before desktop tokens: Android UAs include
  // "Linux", and iPhone/iPad UAs include "Mac OS X".
  if (ua.contains('iPad')) return 'iPadOS';
  if (ua.contains('iPhone') || ua.contains('iPod')) return 'iOS';
  if (ua.contains('Android')) return 'Android';
  if (ua.contains('CrOS')) return 'ChromeOS';
  if (ua.contains('Windows')) return 'Windows';
  if (ua.contains('Mac OS X') || ua.contains('Macintosh')) return 'macOS';
  if (ua.contains('Linux')) return 'Linux';
  final lowerPlatform = platform.toLowerCase();
  if (lowerPlatform.contains('win')) return 'Windows';
  if (lowerPlatform.contains('mac')) return 'macOS';
  if (lowerPlatform.contains('linux')) return 'Linux';
  return null;
}
