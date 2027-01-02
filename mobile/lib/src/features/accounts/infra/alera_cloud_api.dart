import 'dart:convert';
import 'dart:typed_data';
import 'dart:async';
import 'dart:io' show HttpDate;

import 'package:alera_mobile/src/features/runtime/domain/connection_attempt.dart';

import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_admin_account.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_device.dart';
import 'package:alera_mobile/src/features/accounts/domain/runtime_push_preferences.dart';
import 'package:http/http.dart' as http;
import 'package:alera_configuration/alera_configuration.dart';

/// Only an explicit HTTPS origin or literal loopback HTTP is accepted.
Uri normalizeCloudOrigin(String value) {
  final raw = value.trim();
  final uri = Uri.tryParse(raw);
  if (uri == null ||
      raw.length > 2048 ||
      raw.contains(RegExp(r'[\s\\\x00-\x1f\x7f]')) ||
      !uri.hasAuthority ||
      uri.host.isEmpty ||
      uri.userInfo.isNotEmpty ||
      raw.contains('@') ||
      uri.hasQuery ||
      uri.hasFragment ||
      (uri.path.isNotEmpty && uri.path != '/')) {
    throw const FormatException(
      'Enter an HTTPS server origin, without a path or credentials.',
    );
  }
  final host = uri.host.toLowerCase();
  final loopback = host == 'localhost' || host == '::1' || host == '127.0.0.1';
  if (uri.scheme != 'https' && !(uri.scheme == 'http' && loopback)) {
    throw const FormatException(
      'HTTPS is required (HTTP is allowed only on loopback).',
    );
  }
  if (uri.port <= 0 || uri.port > 65535) {
    throw const FormatException('Invalid server port.');
  }
  return Uri(
    scheme: uri.scheme,
    host: host,
    port: uri.hasPort ? uri.port : null,
    path: '/',
  );
}

class const AleraCloudConfiguration({
  required final Uri baseUri,
  final Duration requestTimeout = const Duration(seconds: 20),
}) {
  // An explicit distributor-configured self-hosted endpoint is required.
  static const String defaultBaseUrl = '';

  factory fromEnvironment() {
    const configured = String.fromEnvironment(
      'ALERA_CLOUD_BASE_URL',
      defaultValue: defaultBaseUrl,
    );
    if (configured.trim().isEmpty) {
      return AleraCloudConfiguration(baseUri: Uri());
    }
    try {
      final candidate = AleraCloudConfiguration(
        baseUri: normalizeCloudOrigin(configured),
      );
      return candidate.isPrivateOrigin
          ? candidate
          : AleraCloudConfiguration(baseUri: Uri());
    } on FormatException {
      return AleraCloudConfiguration(baseUri: Uri());
    }
  }

  bool get isPrivateOrigin {
    try {
      final host = normalizeCloudOrigin(baseUri.toString()).host
          .toLowerCase()
          .replaceFirst(RegExp(r'\.+$'), '');
      return host != 'alera.build' && !host.endsWith('.alera.build');
    } on FormatException {
      return false;
    }
  }

  bool get supportsHostedServices => false;
}

class const AleraCloudException(
  final String message, {
  final int? statusCode,
  final String? code,
  final Duration? retryAfter,
}) implements Exception {
  @override
  String toString() => message;
}

abstract interface class AleraCloudApi {
  Future<CloudEnrollmentResult> redeemEnrollment({
    required String code,
    required String deviceId,
    required String deviceName,
  });

  Future<CloudAccountProfile> accountStatus(CloudAccountSession session);

  Future<CloudAccountSession> refreshSession(CloudAccountSession session);

  Future<void> revokeSession(CloudAccountSession session);

  Future<void> registerPushToken({
    required CloudAccountSession session,
    required String token,
    required String platform,
  });

  Future<void> deletePushToken(CloudAccountSession session);

  Future<void> putSubscription({
    required CloudAccountSession session,
    required String runtimeId,
    required RuntimePushPreferences preferences,
  });

  Future<void> deleteSubscription({
    required CloudAccountSession session,
    required String runtimeId,
  });
}

abstract interface class AleraRelayCloudApi {
  Future<List<CloudRuntimeProfile>> discoverRuntimes(
    CloudAccountSession session,
  );

  Future<CloudRelayIdentityRegistration> registerRelayIdentity({
    required CloudAccountSession session,
    required String publicKey,
    required int keyVersion,
  });

  Future<CloudRelayGrant> requestRelayGrant({
    required CloudAccountSession session,
    required String runtimeId,
  });
}

abstract interface class AleraMobileAuthApi {
  Future<CloudAuthTransaction> createMobileAuthTransaction({
    required String provider,
    required String redirectUri,
    required String codeChallenge,
    required String clientId,
    required String deviceName,
  });

  Future<CloudAccountSession> exchangeMobileAuth({
    required String transactionId,
    required String state,
    required String code,
    required String codeVerifier,
  });
}

class HttpAleraCloudApi({
  required final AleraCloudConfiguration configuration,
  http.Client? client,
}) implements
    AleraCloudApi,
    AleraRelayCloudApi,
    AleraMobileAuthApi,
    AleraConfigurationCloudApi {
  this : _client = client ?? http.Client();

  final http.Client _client;

  Uri get _origin => _canonicalSelfHostedBase(configuration.baseUri);

  void _requireSession(CloudAccountSession session) {
    _boundSession(session);
  }

  void close() => _client.close();

  @override
  Future<Map<String, Object?>> configurationRequest(
    CloudAccountSession session,
    String action,
    Map<String, Object?> payload,
  ) {
    if (!configuration.isPrivateOrigin) {
      throw const AleraCloudException(
        'Configuration sync requires your own private server.',
      );
    }
    _requireSession(session);
    if (action == 'publish') {
      requirePrivatePreferences(
        ConfigurationDocument(jsonMap(payload['document'])),
      );
    }
    final path = switch (action) {
      'head' || 'publish' => 'v1/configuration',
      'history' => 'v1/configuration/history',
      'revision' => 'v1/configuration/revisions/${payload['revision'] as int}',
      _ => throw ArgumentError('Unsupported configuration action'),
    };
    return _sendJson(
      action == 'publish' ? 'POST' : 'GET',
      path,
      accessToken: _boundSession(session).accessToken,
      body: action == 'publish' ? payload : null,
    );
  }

  @override
  Future<CloudEnrollmentResult> redeemEnrollment({
    required String code,
    required String deviceId,
    required String deviceName,
  }) async {
    final payload = await _sendJson(
      'POST',
      'v1/mobile/enrollments/redeem',
      body: <String, Object?>{
        'code': code,
        'deviceId': deviceId,
        'deviceName': deviceName,
      },
    );
    final result = CloudEnrollmentResult.fromJson(payload);
    // Only our authenticated transport, never a response-supplied field,
    // establishes the deployment identity for a newly enrolled session.
    return CloudEnrollmentResult(
      session: result.session.copyWith(cloudOrigin: _origin.toString()),
      runtimeId: result.runtimeId,
    );
  }

  /// Signs in with an operator-created account on a self-hosted server.
  /// The device still needs approval before it can discover or reach a Host.
  Future<CloudAccountSession> signInLocal({
    required String login,
    required String password,
    required String deviceId,
    required String deviceName,
  }) async {
    final payload = await _sendJson(
      'POST',
      'v1/auth/local/login',
      body: <String, Object?>{
        'login': login,
        'password': password,
        'clientId': deviceId,
        'clientKind': 'mobile',
        'deviceName': deviceName,
      },
    );
    // As with enrollment, only our transport establishes the origin.
    return CloudAccountSession.fromJson(payload)
        .copyWith(cloudOrigin: _origin.toString());
  }

  @override
  Future<CloudAccountProfile> accountStatus(CloudAccountSession session) async {
    _requireSession(session);
    final payload = await _sendJson(
      'GET',
      'v1/account',
      accessToken: _boundSession(session).accessToken,
    );
    final account = _map(payload['account']);
    return CloudAccountProfile.fromJson(account.isEmpty ? payload : account);
  }

  @override
  Future<CloudAccountSession> refreshSession(
    CloudAccountSession session,
  ) async {
    _requireSession(session);
    final payload = await _sendJson(
      'POST',
      'v1/auth/refresh',
      body: <String, Object?>{
        'refreshToken': _boundSession(session).refreshToken,
      },
    );
    final tokenPayload = _map(payload['session']);
    final source = tokenPayload.isEmpty ? payload : tokenPayload;
    final accessToken = _requiredString(source, 'accessToken');
    final refreshToken =
        _optionalString(source, 'refreshToken') ?? session.refreshToken;
    return session.copyWith(
      accessToken: accessToken,
      refreshToken: refreshToken,
      accessTokenExpiresAt: _expiration(source),
    );
  }

  @override
  Future<void> revokeSession(CloudAccountSession session) async {
    _requireSession(session);
    await _sendJson(
      'POST',
      'v1/auth/revoke',
      body: <String, Object?>{
        'refreshToken': _boundSession(session).refreshToken,
      },
    );
  }

  @override
  Future<void> registerPushToken({
    required CloudAccountSession session,
    required String token,
    required String platform,
  }) async {
    _requireSession(session);
    await _sendJson(
      'PUT',
      'v1/mobile/push-token',
      accessToken: _boundSession(session).accessToken,
      body: <String, Object?>{'token': token, 'platform': platform},
    );
  }

  @override
  Future<void> deletePushToken(CloudAccountSession session) async {
    _requireSession(session);
    await _sendJson(
      'DELETE',
      'v1/mobile/push-token',
      accessToken: _boundSession(session).accessToken,
    );
  }

  @override
  Future<void> putSubscription({
    required CloudAccountSession session,
    required String runtimeId,
    required RuntimePushPreferences preferences,
  }) async {
    _requireSession(session);
    await _sendJson(
      'PUT',
      'v1/mobile/subscriptions/${Uri.encodeComponent(runtimeId)}',
      accessToken: _boundSession(session).accessToken,
      body: <String, Object?>{
        'categories': <String, bool>{
          'attention': preferences.attention,
          'done': preferences.done,
          'terminalExit': preferences.terminalExit,
        },
      },
    );
  }

  @override
  Future<void> deleteSubscription({
    required CloudAccountSession session,
    required String runtimeId,
  }) async {
    _requireSession(session);
    await _sendJson(
      'DELETE',
      'v1/mobile/subscriptions/${Uri.encodeComponent(runtimeId)}',
      accessToken: _boundSession(session).accessToken,
    );
  }

  @override
  Future<List<CloudRuntimeProfile>> discoverRuntimes(
    CloudAccountSession session,
  ) async {
    _requireSession(session);
    final payload = await _sendJson(
      'GET',
      'v1/mobile/runtimes',
      accessToken: _boundSession(session).accessToken,
    );
    final runtimes = payload['runtimes'];
    if (runtimes is! List) return const <CloudRuntimeProfile>[];
    return <CloudRuntimeProfile>[
      for (final item in runtimes) CloudRuntimeProfile.fromJson(_map(item)),
    ];
  }

  /// Every account of the server, or null when this account does not manage
  /// them: it is no administrator, or the server is older.
  Future<CloudAdminAccounts?> listAdminAccounts(
    CloudAccountSession session,
  ) async {
    try {
      return CloudAdminAccounts.fromJson(
        await _sendJson(
          'GET',
          'v1/account/admin/accounts',
          accessToken: _boundSession(session).accessToken,
        ),
      );
    } on AleraCloudException catch (error) {
      if (error.statusCode == 403 || error.statusCode == 404) return null;
      rethrow;
    }
  }

  /// [password] proves again who asks. The server wants none from an account
  /// that signs in with a provider only.
  Future<void> changeAdminAccount({
    required CloudAccountSession session,
    required String accountId,
    required CloudAdminAction action,
    String? password,
  }) => _sendJson(
    'POST',
    'v1/account/admin/change',
    accessToken: _boundSession(session).accessToken,
    body: <String, Object?>{
      'accountId': accountId,
      'action': action.name,
      'password': ?password,
    },
  );

  /// Every device of the account that has not been removed.
  Future<List<CloudDevice>> listDevices(CloudAccountSession session) async {
    final payload = await _sendJson(
      'GET',
      'v1/devices',
      accessToken: _boundSession(session).accessToken,
    );
    return [
      for (final item in payload['devices'] as List<Object?>? ?? const [])
        CloudDevice.fromJson(_map(item)),
    ];
  }

  Future<CloudDeviceChallenge> requestDeviceChallenge(
    CloudAccountSession session,
  ) async => CloudDeviceChallenge.fromJson(
    await _sendJson(
      'POST',
      'v1/devices/challenge',
      accessToken: _boundSession(session).accessToken,
      body: const {},
    ),
  );

  Future<void> changeDevice({
    required CloudAccountSession session,
    required CloudDeviceChallenge challenge,
    required String proof,
    required CloudDeviceAction action,
    required CloudDevice device,
    required String value,
  }) => _sendJson(
    'POST',
    'v1/devices/change',
    accessToken: _boundSession(session).accessToken,
    body: <String, Object?>{
      'challengeId': challenge.id,
      'proof': proof,
      'action': action.name,
      'kind': device.kind,
      'id': device.id,
      'value': value,
    },
  );

  @override
  Future<CloudRelayIdentityRegistration> registerRelayIdentity({
    required CloudAccountSession session,
    required String publicKey,
    required int keyVersion,
  }) async {
    _requireSession(session);
    final payload = await _sendJson(
      'POST',
      'v1/relay/identity',
      accessToken: _boundSession(session).accessToken,
      body: <String, Object?>{'publicKey': publicKey, 'keyVersion': keyVersion},
    );
    return CloudRelayIdentityRegistration.fromJson(payload);
  }

  @override
  Future<CloudRelayGrant> requestRelayGrant({
    required CloudAccountSession session,
    required String runtimeId,
  }) async {
    _requireSession(session);
    final payload = await _sendJson(
      'POST',
      'v1/relay/grants',
      accessToken: _boundSession(session).accessToken,
      body: <String, Object?>{'runtimeId': runtimeId},
    );
    final grant = CloudRelayGrant.fromJson(payload);
    final expected = _origin.replace(
      scheme: _origin.scheme == 'https' ? 'wss' : 'ws',
      pathSegments: ['v1', 'relay', runtimeId],
    );
    if (grant.relayUrl != expected) {
      throw const AleraCloudException(
        'Relay must use the configured self-hosted Cloud origin and runtime.',
        code: 'relay_origin_mismatch',
      );
    }
    return grant;
  }

  @override
  Future<CloudAuthTransaction> createMobileAuthTransaction({
    required String provider,
    required String redirectUri,
    required String codeChallenge,
    required String clientId,
    required String deviceName,
  }) async {
    throw const AleraCloudException(
      'Third-party OAuth is disabled. Enroll from your self-hosted Runtime.',
      code: 'third_party_auth_disabled',
    );
  }

  @override
  Future<CloudAccountSession> exchangeMobileAuth({
    required String transactionId,
    required String state,
    required String code,
    required String codeVerifier,
  }) async {
    throw const AleraCloudException(
      'Third-party OAuth is disabled. Enroll from your self-hosted Runtime.',
      code: 'third_party_auth_disabled',
    );
  }

  static Uri _canonicalSelfHostedBase(Uri base) {
    try {
      final origin = normalizeCloudOrigin(base.toString());
      if (AleraCloudConfiguration(baseUri: origin).isPrivateOrigin) {
        return origin;
      }
    } on FormatException {
      // A missing or rejected deployment never becomes a network destination.
    }
    throw const AleraCloudException(
      'Cloud is disabled until an explicit self-hosted HTTPS endpoint is configured.',
      code: 'self_hosted_cloud_required',
    );
  }

  CloudAccountSession _boundSession(CloudAccountSession session) {
    final configured = _canonicalSelfHostedBase(configuration.baseUri);
    Uri? saved;
    try {
      final origin = session.cloudOrigin;
      if (origin != null) saved = _canonicalSelfHostedBase(Uri.parse(origin));
    } on Object {
      // A legacy or rejected endpoint is never a trusted credential origin.
    }
    if (saved != configured) {
      throw const AleraCloudException(
        'Saved account is not bound to this self-hosted Cloud. Re-enroll from your Runtime.',
        code: 'cloud_account_origin_mismatch',
      );
    }
    return session;
  }

  Future<Map<String, Object?>> _sendJson(
    String method,
    String path, {
    String? accessToken,
    Map<String, Object?>? body,
  }) async {
    _canonicalSelfHostedBase(configuration.baseUri);
    final abort = Completer<void>();
    final scope = ConnectionAttempt.current;
    scope?.check();
    final request = http.AbortableRequest(
      method,
      _origin.resolve(path),
      abortTrigger: scope == null
          ? abort.future
          : Future.any([abort.future, scope.cancelled]),
    );
    // Do not forward tokens or configuration through a redirect to a third party.
    request.followRedirects = false;
    request.headers['accept'] = 'application/json';
    if (body != null) {
      request.headers['content-type'] = 'application/json';
      request.body = jsonEncode(body);
    }
    if (accessToken != null) {
      request.headers['authorization'] = 'Bearer $accessToken';
    }
    final operation = () async {
      final streamed = await _client.send(request);
      final bytes = BytesBuilder(copy: false);
      await for (final chunk in streamed.stream) {
        if (bytes.length + chunk.length > 4 * 1024 * 1024) {
          throw const FormatException('Cloud response exceeds its size limit.');
        }
        bytes.add(chunk);
      }
      return http.Response.bytes(
        bytes.takeBytes(),
        streamed.statusCode,
        headers: streamed.headers,
      );
    }();
    late final http.Response response;
    try {
      response = await operation.timeout(configuration.requestTimeout);
    } finally {
      if (!abort.isCompleted) abort.complete();
    }
    var decoded = const <String, Object?>{};
    if (response.body.trim().isNotEmpty) {
      try {
        decoded = _decodeMap(response.body);
      } on AleraCloudException {
        if (response.statusCode >= 200 && response.statusCode < 300) rethrow;
      }
    }
    if (response.statusCode < 200 || response.statusCode >= 300) {
      final error = _map(decoded['error']);
      throw AleraCloudException(
        _optionalString(error, 'message') ??
            _optionalString(decoded, 'message') ??
            'Cloud request failed',
        statusCode: response.statusCode,
        retryAfter: _retryAfter(response.headers['retry-after']),
        code:
            _optionalString(error, 'code') ?? _optionalString(decoded, 'code'),
      );
    }
    return decoded;
  }
}

Duration? _retryAfter(String? value) {
  final seconds = int.tryParse(value ?? '');
  if (seconds != null && seconds >= 0) return Duration(seconds: seconds);
  if (value != null) {
    try {
      final delay = HttpDate.parse(value).difference(DateTime.now().toUtc());
      return delay.isNegative ? Duration.zero : delay;
    } on FormatException {
      return null;
    }
  }
  return null;
}

Map<String, Object?> _decodeMap(String encoded) {
  try {
    return _map(jsonDecode(encoded));
  } on FormatException {
    throw const AleraCloudException('Cloud response was not valid JSON');
  }
}

Map<String, Object?> _map(Object? value) {
  if (value is Map<String, Object?>) {
    return value;
  }
  if (value is Map) {
    return value.map((key, value) => MapEntry(key.toString(), value));
  }
  return const <String, Object?>{};
}

String _requiredString(Map<String, Object?> json, String key) {
  final value = _optionalString(json, key);
  if (value == null) {
    throw FormatException('Missing $key');
  }
  return value;
}

String? _optionalString(Map<String, Object?> json, String key) {
  final value = json[key];
  return value is String && value.trim().isNotEmpty ? value.trim() : null;
}

DateTime _expiration(Map<String, Object?> json) {
  final encoded = _optionalString(json, 'accessTokenExpiresAt');
  if (encoded != null) {
    return DateTime.parse(encoded).toUtc();
  }
  final raw = json['expiresIn'];
  final seconds = raw is int ? raw : int.tryParse(raw?.toString() ?? '');
  if (seconds == null) {
    throw const FormatException('Missing accessTokenExpiresAt');
  }
  return DateTime.now().toUtc().add(Duration(seconds: seconds));
}

abstract interface class AleraConfigurationCloudApi {
  Future<Map<String, Object?>> configurationRequest(
    CloudAccountSession session,
    String action,
    Map<String, Object?> payload,
  );
}
