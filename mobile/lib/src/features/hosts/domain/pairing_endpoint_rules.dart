import 'dart:io';

void validatePairingEndpoint(
  String endpoint, {
  String? endpointNetwork,
  String? serverCertificateSha256,
}) {
  final uri = Uri.tryParse(endpoint.trim());
  if (uri == null ||
      uri.scheme.isEmpty ||
      uri.host.isEmpty ||
      (uri.scheme != 'ws' && uri.scheme != 'wss')) {
    throw const FormatException('Pairing endpoint must use ws:// or wss://');
  }
  if (!uri.hasPort || uri.port == 0) {
    throw const FormatException('Pairing endpoint must include a valid port');
  }
  if (endpointNetwork == 'lan' || serverCertificateSha256 != null) {
    if (endpointNetwork != 'lan' ||
        uri.scheme != 'wss' ||
        !_isPrivateLanIpv4(uri.host) ||
        uri.userInfo.isNotEmpty ||
        (uri.path.isNotEmpty && uri.path != '/') ||
        uri.hasQuery ||
        uri.hasFragment ||
        !isValidLanCertificatePin(serverCertificateSha256)) {
      throw const FormatException(
        'LAN pairing requires a private IPv4 wss:// endpoint and a SHA-256 certificate pin',
      );
    }
  }
  if (uri.scheme == 'ws' &&
      !_isLocalPairingHost(uri.host) &&
      !_isPrivateOverlayPairingHost(uri.host) &&
      !(endpointNetwork == 'netbird' && _isDnsHostname(uri.host))) {
    throw const FormatException(
      'Plaintext pairing endpoint must use localhost, loopback, or a '
      'private overlay address',
    );
  }
}

bool isValidLanCertificatePin(String? pin) =>
    pin != null && pin.length == 64 && RegExp(r'^[0-9a-f]+$').hasMatch(pin);

bool _isPrivateLanIpv4(String host) {
  final address = InternetAddress.tryParse(host);
  if (address == null || address.type != InternetAddressType.IPv4) {
    return false;
  }
  final bytes = address.rawAddress;
  return bytes[0] == 10 ||
      (bytes[0] == 172 && bytes[1] >= 16 && bytes[1] <= 31) ||
      (bytes[0] == 192 && bytes[1] == 168);
}

bool _isDnsHostname(String host) {
  final normalized = host.toLowerCase().trim().replaceFirst(RegExp(r'\.$'), '');
  return normalized.isNotEmpty &&
      normalized.contains('.') &&
      !normalized.contains(':') &&
      !normalized.startsWith('.') &&
      !normalized.endsWith('.') &&
      normalized
          .split('.')
          .every(
            (label) =>
                label.isNotEmpty &&
                label.length <= 63 &&
                !label.startsWith('-') &&
                !label.endsWith('-') &&
                label.codeUnits.every(
                  (code) =>
                      (code >= 48 && code <= 57) ||
                      (code >= 65 && code <= 90) ||
                      (code >= 97 && code <= 122) ||
                      code == 45,
                ),
          );
}

bool _isLocalPairingHost(String host) {
  final normalized = host.toLowerCase();
  if (normalized == 'localhost') {
    return true;
  }
  return InternetAddress.tryParse(host)?.isLoopback ?? false;
}

/// Private overlay ranges (IPv4 100.64.0.0/10, IPv6 fd7a:115c:a1e0::/48).
/// Traffic to these addresses rides the device's WireGuard tunnel, so
/// plaintext ws:// is acceptable. Mirrors the runtime's `is_tailscale_ip`.
bool _isPrivateOverlayPairingHost(String host) {
  final address = InternetAddress.tryParse(host);
  if (address == null) {
    return false;
  }
  final bytes = address.rawAddress;
  if (address.type == InternetAddressType.IPv4) {
    return bytes[0] == 100 && bytes[1] >= 64 && bytes[1] <= 127;
  }
  return bytes.length >= 6 &&
      bytes[0] == 0xfd &&
      bytes[1] == 0x7a &&
      bytes[2] == 0x11 &&
      bytes[3] == 0x5c &&
      bytes[4] == 0xa1 &&
      bytes[5] == 0xe0;
}
