import 'dart:convert';

import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/accounts/infra/local_cloud_account_repository.dart';

/// Stored independently from sessions. Read once before starting Riverpod so
/// an in-flight operation can never observe a different server configuration.
class CloudServerSettings {
  CloudServerSettings({SecureValueStore? store})
    : _store = store ?? FlutterSecureValueStore();

  final SecureValueStore _store;
  static const _key = 'alera.mobile.cloudServerOrigin.v1';

  Future<AleraCloudConfiguration> load() async {
    final value = await _store.read(_key);
    if (value == null) return AleraCloudConfiguration.fromEnvironment();
    if (value.isEmpty) return AleraCloudConfiguration(baseUri: Uri());
    try {
      final candidate = AleraCloudConfiguration(baseUri: normalizeCloudOrigin(value));
      if (candidate.isPrivateOrigin) return candidate;
    } on FormatException {
      // Old malformed settings must not prevent local pairing or startup.
    }
    return AleraCloudConfiguration(baseUri: Uri());
  }

  Future<void> save(String origin) async {
    if (origin.trim().isEmpty) {
      await _store.write(_key, '');
      return;
    }
    final normalized = normalizeCloudOrigin(origin);
    if (!AleraCloudConfiguration(baseUri: normalized).isPrivateOrigin) {
      throw const FormatException('Enter your own private cloud server.');
    }
    await _store.write(_key, normalized.toString());
  }

  Future<void> reset() => _store.delete(_key);
}

/// Namespace all cloud credentials, including E2E keys, by the exact origin.
/// Do not adopt unbound legacy credentials, whose issuing origin is unknown.
/// The installation ID remains global to preserve existing local pairings.
class OriginSecureValueStore implements SecureValueStore {
  OriginSecureValueStore(Uri origin, {SecureValueStore? store})
    : _prefix =
          'alera.mobile.cloudOrigin.v1.${base64UrlEncode(utf8.encode(AleraCloudConfiguration(baseUri: origin).isPrivateOrigin ? normalizeCloudOrigin(origin.toString()).toString() : 'disabled'))}.',
      _store = store ?? FlutterSecureValueStore();

  final String _prefix;
  final SecureValueStore _store;

  String _scoped(String key) =>
      key == 'alera.mobile.cloudInstallationId.v1' ? key : '$_prefix$key';

  @override
  Future<String?> read(String key) => _store.read(_scoped(key));
  @override
  Future<void> write(String key, String value) =>
      _store.write(_scoped(key), value);
  @override
  Future<void> delete(String key) => _store.delete(_scoped(key));
}
