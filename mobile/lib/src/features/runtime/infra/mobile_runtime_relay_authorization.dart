part of 'mobile_runtime_client.dart';

const relayControlProtocol = 'alera-relay-control-v1';
const relayRenewalCapability = 'relayAuthorizationRenewalV1';

extension MobileRuntimeRelayAuthorization on MobileRuntimeClient {
  void _startRelayRenewal() {
    if (_requestRelayGrant == null ||
        _channel.protocol != relayControlProtocol ||
        !_runtimeCapabilities.contains(relayRenewalCapability)) {
      return;
    }
    final expiry = _grantExpiry(_relayGrant!);
    _relayRenewalRetryIndex = 0;
    final remaining = expiry.difference(DateTime.now().toUtc());
    _relayExpiryTimer?.cancel();
    _relayExpiryTimer = Timer(
      remaining.isNegative ? Duration.zero : remaining,
      () {
        if (isConnectionUsable) {
          _handleSocketError(const RuntimeConnectionLost());
        }
      },
    );
    final delay = remaining - const Duration(seconds: 30);
    _relayRenewalTimer?.cancel();
    _relayRenewalTimer = Timer(
      delay.isNegative ? Duration.zero : delay,
      () => unawaited(_renewRelayAuthorization()),
    );
  }

  Future<void> _renewRelayAuthorization() async {
    if (!isConnectionUsable || _renewalAttempt != null) return;
    if (!_relayAuthorizationStillValid()) return;
    final attempt = ConnectionAttempt(timeout: const Duration(seconds: 25));
    _renewalAttempt = attempt;
    try {
      await attempt.run(() async {
        final previous = _relayGrant!;
        final renewed = await _requestRelayGrant!();
        attempt.check();
        if (!_relayAuthorizationStillValid()) return;
        if (renewed.accountId != previous.accountId ||
            renewed.runtimeId != previous.runtimeId ||
            renewed.clientId != previous.clientId ||
            renewed.clientKind != previous.clientKind ||
            renewed.clientKeyVersion != previous.clientKeyVersion ||
            renewed.clientPublicKey != previous.clientPublicKey ||
            renewed.runtimePublicKey != previous.runtimePublicKey ||
            !_grantExpiry(renewed).isAfter(_grantExpiry(previous))) {
          throw const RelayCryptoException('Relay renewal changed identity.');
        }
        final runtime = await requestMap('mobile.relayAuthorization.renew', {
          'grant': renewed.grant,
        }, const Duration(seconds: 10));
        attempt.check();
        if (!_relayAuthorizationStillValid()) return;
        final expiry = _grantExpiry(renewed).millisecondsSinceEpoch ~/ 1000;
        if (runtime['expiresAt'] != expiry) {
          throw const FormatException('Invalid runtime renewal response.');
        }
        final reply = Completer<Map<String, Object?>>();
        _relayAuthorizationReply = reply;
        final id = ++_relayAuthorizationId;
        // A browser socket sends only typed data as a binary message.
        _channel.sink.add(
          Uint8List.fromList(<int>[
            0,
            0,
            ...utf8.encode(
              jsonEncode({
                'type': 'auth.renew',
                'id': id,
                'grant': renewed.grant,
              }),
            ),
          ]),
        );
        final response = await reply.future.timeout(
          const Duration(seconds: 10),
        );
        attempt.check();
        if (!_relayAuthorizationStillValid()) return;
        if (response['code'] == 'relay_authorization_unavailable') {
          throw const AleraCloudException(
            'Relay authorization is temporarily unavailable.',
            statusCode: 503,
          );
        }
        if (response['type'] != 'auth.renewed' ||
            response['expiresAt'] != expiry) {
          throw const FormatException('Relay renewal was rejected.');
        }
        _relayGrant = renewed;
        _startRelayRenewal();
      });
    } on Object catch (error, stackTrace) {
      if (!_relayAuthorizationStillValid()) return;
      if (!isRetryableHostFailure(error)) {
        _handleSocketError(error, stackTrace);
      } else {
        // Use bounded jittered backoff, including the server's Retry-After.
        // If the wait outlasts this grant, expiry retires the connection;
        // the shared grant request lane preserves the remaining cooldown.
        final delay = hostRetryDelay(_relayRenewalRetryIndex, error);
        if (_relayRenewalRetryIndex < 5) _relayRenewalRetryIndex++;
        final remaining = _grantExpiry(_relayGrant!)
            .difference(DateTime.now().toUtc());
        if (delay < remaining) {
          _relayRenewalTimer = Timer(
            delay,
            () => unawaited(_renewRelayAuthorization()),
          );
        }
      }
    } finally {
      attempt.cancel();
      if (identical(_renewalAttempt, attempt)) _renewalAttempt = null;
      _relayAuthorizationReply = null;
    }
  }

  bool _relayAuthorizationStillValid() {
    if (!isConnectionUsable) return false;
    if (!_grantExpiry(_relayGrant!).isAfter(DateTime.now().toUtc())) {
      _handleSocketError(const RuntimeConnectionLost());
      return false;
    }
    return true;
  }

  bool _handleRelayControl(Object? raw) {
    if (raw is! List<int> || raw.length < 2 || raw[0] != 0 || raw[1] != 0) {
      return false;
    }
    try {
      if (_channel.protocol != relayControlProtocol || raw.length > 16384) {
        throw const FormatException('Invalid relay control.');
      }
      final value = asJsonMap(jsonDecode(utf8.decode(raw.sublist(2))));
      final reply = _relayAuthorizationReply;
      if (value['id'] == _relayAuthorizationId &&
          reply != null &&
          !reply.isCompleted) {
        reply.complete(value);
      }
    } on Object catch (error, stackTrace) {
      _handleSocketError(error, stackTrace);
    }
    return true;
  }

  void _stopRelayRenewal() {
    _relayRenewalTimer?.cancel();
    _relayExpiryTimer?.cancel();
    _renewalAttempt?.cancel();
  }
}

DateTime _grantExpiry(CloudRelayGrant grant) {
  final parts = grant.grant.split('.');
  if (parts.length != 3) throw const FormatException('Invalid relay grant.');
  final claims = asJsonMap(
    jsonDecode(utf8.decode(base64Url.decode(base64Url.normalize(parts[1])))),
  );
  final expiry = claims['exp'];
  if (expiry is! int) {
    throw const FormatException('Missing relay grant expiry.');
  }
  return DateTime.fromMillisecondsSinceEpoch(expiry * 1000, isUtc: true);
}
