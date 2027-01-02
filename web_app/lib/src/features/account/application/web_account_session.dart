import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/infra/device_identity_store.dart';
import 'package:alera_web/src/features/account/infra/web_session_store.dart';
import 'package:alera_web/src/features/workbench/domain/web_host_retry_policy.dart';

/// This browser is signed in but its key has not been approved yet.
class const BrowserApprovalRequired() implements Exception {
  @override
  String toString() => 'This browser is waiting for approval.';
}

/// One signed-in account. Every token change is saved, so a reload can resume.
class WebAccountSession._(
  final HttpAleraCloudApi _api,
  final WebSessionStore _store,
  final BrowserDeviceIdentity identity,
  CloudAccountSession _session,
) {
  CloudAccountSession _current = _session;
  Future<CloudAccountSession>? _refreshing;
  final _ended = Completer<void>();

  /// Completes on sign-out, or once the server refuses to renew the session.
  Future<void> get ended => _ended.future;

  static const _keyVersion = 1;
  static const _refreshMargin = Duration(seconds: 60);

  String get email => _current.account.email;

  static Future<WebAccountSession> signIn({
    required HttpAleraCloudApi api,
    required DeviceIdentityStore identities,
    required WebSessionStore store,
    required String login,
    required String password,
    bool remember = false,
    String deviceName = 'Alera Web',
  }) async {
    Future<WebAccountSession> open(BrowserDeviceIdentity identity) async => ._(
      api,
      store,
      identity,
      await api.signInLocal(
        login: login,
        password: password,
        deviceId: identity.deviceId,
        deviceName: deviceName,
      ),
    );
    WebAccountSession session;
    try {
      session = await open(await identities.loadOrCreate());
    } on AleraCloudException catch (error) {
      if (error.code != 'private_account_required') rethrow;
      // The password was accepted but this device was removed, which is final
      // for its id. A new identity starts over as waiting for approval.
      session = await open(await identities.replace());
    }
    try {
      await session._registerIdentity();
    } on Object {
      session._end();
      rethrow;
    }
    session._save(remember: remember);
    return session;
  }

  /// Resumes the session saved before a reload or remembered from the last
  /// visit. Needs no request: the first
  /// one refreshes the tokens if they have expired meanwhile.
  static Future<WebAccountSession?> restore({
    required HttpAleraCloudApi api,
    required DeviceIdentityStore identities,
    required WebSessionStore store,
  }) async {
    final saved = await store.load();
    if (saved == null) return null;
    try {
      final json = jsonDecode(saved) as Map<String, Object?>;
      final identity = await identities.loadOrCreate();
      // The server bound these tokens to the device that signed in.
      if (json['deviceId'] == identity.deviceId) {
        final session = json['session']! as Map<String, Object?>;
        return WebAccountSession._(api, store, identity, .fromJson(session));
      }
    } on Object {
      // A damaged record is worth no more than a missing one.
    }
    store.clear();
    return null;
  }

  void _save({bool? remember}) {
    if (_ended.isCompleted) return;
    _store.save(
      jsonEncode({'deviceId': identity.deviceId, 'session': _current.toJson()}),
      remember: remember,
    );
  }

  void _end() {
    if (_ended.isCompleted) return;
    _store.clear();
    _ended.complete();
  }

  Future<void> _registerIdentity() async {
    final publicKey = base64UrlNoPadding(identity.key.publicBytes);
    final registered = await _authorized(
      (session) => _api.registerRelayIdentity(
        session: session,
        publicKey: publicKey,
        keyVersion: _keyVersion,
      ),
    );
    if (registered.clientId != identity.deviceId ||
        registered.publicKey != publicKey) {
      throw const FormatException('The server returned another device.');
    }
  }

  /// Approved Hosts of this account that are online now.
  Future<List<CloudRuntimeProfile>> listHosts() async {
    try {
      return await _authorized(_api.discoverRuntimes);
    } on AleraCloudException catch (error) {
      if (error.code == 'relay_disabled') {
        throw const BrowserApprovalRequired();
      }
      rethrow;
    }
  }

  Future<List<CloudDevice>> listDevices() => _authorized(_api.listDevices);

  Future<CloudAdminAccounts?> listAdminAccounts() =>
      _authorized(_api.listAdminAccounts);

  Future<void> changeAdminAccount(
    String accountId,
    CloudAdminAction action,
    String? password,
  ) => _authorized(
    (session) => _api.changeAdminAccount(
      session: session,
      accountId: accountId,
      action: action,
      password: password,
    ),
  );

  /// The server accepts a change only from an approved device that proves it
  /// holds its key, so knowing the password is not enough.
  Future<void> changeDevice(
    CloudDevice device,
    CloudDeviceAction action, {
    String value = '',
  }) => _authorized((session) async {
    final challenge = await _api.requestDeviceChallenge(session);
    await _api.changeDevice(
      session: session,
      challenge: challenge,
      action: action,
      device: device,
      value: value,
      proof: await deviceKeyProof(
        identity: identity.key,
        challengeKey: challenge.publicKey,
        fields: [
          challenge.id,
          session.account.id,
          identity.deviceId,
          action.name,
          device.kind,
          device.id,
          value,
        ],
      ),
    );
  });

  Future<MobileRuntimeClient> connect(String runtimeId) async {
    final attempt = ConnectionAttempt();
    try {
      return await attempt.run(() async {
        Future<CloudRelayGrant> requestGrant() => _authorized(
          (session) =>
              _api.requestRelayGrant(session: session, runtimeId: runtimeId),
        );
        final client = await MobileRuntimeClient.connectRelay(
          grant: await requestGrant(),
          identity: identity.key,
          requestGrant: requestGrant,
        );
        try {
          try {
            await client.authenticateRelay(cloudDeviceId: identity.deviceId);
          } on Object catch (error, stackTrace) {
            Error.throwWithStackTrace(
              hostGreetingFailure(error, connected: client.isConnectionUsable),
              stackTrace,
            );
          }
          attempt.check();
          return client;
        } on Object {
          await client.dispose();
          rethrow;
        }
      });
    } finally {
      attempt.finish();
    }
  }

  Future<void> signOut() {
    _end();
    return _api.revokeSession(_current);
  }

  Future<T> _authorized<T>(
    Future<T> Function(CloudAccountSession session) action,
  ) async {
    if (_current.expiresWithin(_refreshMargin, DateTime.now())) {
      await _refresh();
    }
    final used = _current;
    try {
      return await action(used);
    } on AleraCloudException catch (error) {
      if (error.statusCode != 401) rethrow;
      // Another request may already have replaced the rejected token.
      if (identical(used, _current)) await _refresh();
      return action(_current);
    }
  }

  // Refresh tokens rotate, so concurrent requests must share one refresh.
  Future<CloudAccountSession> _refresh() => _refreshing ??= _api
      .refreshSession(_current)
      .then(
        (session) {
          _current = session;
          _save();
          return session;
        },
        onError: (Object error, StackTrace stackTrace) {
          if (error is AleraCloudException && error.statusCode == 401) _end();
          Error.throwWithStackTrace(error, stackTrace);
        },
      )
      .whenComplete(() => _refreshing = null);
}
