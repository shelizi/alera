import 'dart:io';

import 'package:crypto/crypto.dart';

/// Per-connection TLS trust for a certificate pinned by a scanned LAN offer.
/// No system CA, proxy, or global certificate override is used.
class LanCertificateTrust(this.endpoint, this.sha256Pin) {
  final Uri endpoint;
  final String sha256Pin;
  bool _verified = false;

  bool get verified => _verified;

  HttpClient createHttpClient() {
    final client = HttpClient(
      context: SecurityContext(withTrustedRoots: false),
    );
    client.findProxy = (_) => 'DIRECT';
    client.badCertificateCallback = (certificate, host, port) {
      final now = DateTime.now();
      final matches =
          host == endpoint.host &&
          port == endpoint.port &&
          !now.isBefore(certificate.startValidity) &&
          !now.isAfter(certificate.endValidity) &&
          sha256.convert(certificate.der).toString() == sha256Pin;
      _verified = matches;
      return matches;
    };
    return client;
  }
}
