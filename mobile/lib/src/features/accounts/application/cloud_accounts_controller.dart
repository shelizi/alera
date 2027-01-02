import 'dart:async';

import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_admin_account.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_device.dart';
import 'package:alera_mobile/src/features/accounts/domain/runtime_push_preferences.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/accounts/infra/mobile_cloud_sign_in.dart';
import 'package:alera_mobile/src/features/accounts/infra/mobile_device_name.dart';
import 'package:alera_mobile/src/features/accounts/application/relay_identity_controller.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'cloud_accounts_controller.g.dart';

@Riverpod(keepAlive: true)
class CloudAccountsController extends _$CloudAccountsController {
  final Map<String, Future<CloudAccountSession?>> _sessionRefreshes =
      <String, Future<CloudAccountSession?>>{};

  @override
  Future<List<CloudAccountSession>> build() {
    return ref.watch(cloudAccountRepositoryProvider).loadSessions();
  }

  Future<String> redeemEnrollment(String code, {String? deviceName}) async {
    final normalized = code.trim();
    if (normalized.isEmpty) {
      throw const FormatException('Enrollment code is required');
    }
    final resolvedDeviceName =
        (deviceName != null && deviceName.trim().isNotEmpty)
        ? formatMobileDeviceName(deviceName)
        : await readMobileDeviceName();
    final repository = ref.read(cloudAccountRepositoryProvider);
    final installationId = await repository.getOrCreateInstallationId();
    final result = await ref
        .read(aleraCloudApiProvider)
        .redeemEnrollment(
          code: normalized,
          deviceId: installationId,
          deviceName: resolvedDeviceName,
        );
    final current = await future;
    final previous = current
        .where((item) => item.account.id == result.session.account.id)
        .firstOrNull;
    final merged = previous == null
        ? result.session
        : result.session.copyWith(
            subscriptions: <String, RuntimePushPreferences>{
              ...previous.subscriptions,
              ...result.session.subscriptions,
            },
          );
    await repository.saveSession(merged);
    state = AsyncData(_replace(current, merged));
    return merged.account.id;
  }

  Future<String> signIn(String provider) async {
    final repository = ref.read(cloudAccountRepositoryProvider);
    final installationId = await repository.getOrCreateInstallationId();
    final session = await MobileCloudSignIn(
      api: ref.read(aleraMobileAuthApiProvider),
      installationId: installationId,
    ).signIn(provider);
    await repository.saveSession(session);
    final current = await future;
    state = AsyncData(_replace(current, session));
    return session.account.id;
  }

  Future<List<CloudRuntimeProfile>> discoverRuntimes(String accountId) =>
      withSession(
        accountId,
        ref.read(aleraRelayCloudApiProvider).discoverRuntimes,
      );

  Future<List<CloudDevice>> listDevices(String accountId) =>
      withSession(accountId, (session) {
        final api = ref.read(aleraCloudApiProvider);
        if (api is! HttpAleraCloudApi) {
          throw StateError('Device list is unavailable for this server.');
        }
        return api.listDevices(session);
      });

  /// Null when the account is no administrator of its server.
  Future<CloudAdminAccounts?> listAdminAccounts(String accountId) =>
      withSession(accountId, (session) async {
        final api = ref.read(aleraCloudApiProvider);
        return api is HttpAleraCloudApi
            ? await api.listAdminAccounts(session)
            : null;
      });

  Future<void> changeAdminAccount(
    String accountId, {
    required String targetId,
    required CloudAdminAction action,
    String? password,
  }) => withSession(accountId, (session) async {
    final api = ref.read(aleraCloudApiProvider);
    if (api is HttpAleraCloudApi) {
      await api.changeAdminAccount(
        session: session,
        accountId: targetId,
        action: action,
        password: password,
      );
    }
  });

  Future<void> updateRuntimePreferences({
    required String accountId,
    required String runtimeId,
    required RuntimePushPreferences preferences,
  }) async {
    final current = await future;
    final session = current
        .where((item) => item.account.id == accountId)
        .firstOrNull;
    if (session == null) {
      throw StateError('Account session is missing');
    }
    final updated = session.copyWith(
      subscriptions: <String, RuntimePushPreferences>{
        ...session.subscriptions,
        runtimeId: preferences,
      },
    );
    await ref.read(cloudAccountRepositoryProvider).saveSession(updated);
    state = AsyncData(_replace(current, updated));
  }

  Future<CloudAccountSession?> sessionForRequest(
    String accountId, {
    Duration refreshWithin = const Duration(minutes: 5),
  }) async {
    final pending = _sessionRefreshes[accountId];
    if (pending != null) {
      return pending;
    }
    final operation = _refreshSessionForRequest(accountId, refreshWithin);
    _sessionRefreshes[accountId] = operation;
    try {
      return await operation;
    } finally {
      if (identical(_sessionRefreshes[accountId], operation)) {
        _sessionRefreshes.remove(accountId);
      }
    }
  }

  Future<T> withSession<T>(
    String accountId,
    Future<T> Function(CloudAccountSession) request,
  ) async {
    var session = await sessionForRequest(accountId);
    if (session == null) throw StateError('Cloud account session is missing.');
    try {
      return await request(session);
    } on AleraCloudException catch (error) {
      if (error.statusCode != 401 || error.code == 'session_revoked') rethrow;
      final current = await sessionForRequest(accountId);
      session = current?.accessToken != session.accessToken
          ? current
          : await sessionForRequest(
              accountId,
              refreshWithin: const Duration(days: 36500),
            );
      if (session == null) rethrow;
      return request(session);
    }
  }

  Future<CloudAccountSession?> _refreshSessionForRequest(
    String accountId,
    Duration refreshWithin,
  ) async {
    final current = await future;
    final existing = current
        .where((item) => item.account.id == accountId)
        .firstOrNull;
    if (existing == null ||
        !existing.expiresWithin(refreshWithin, DateTime.now().toUtc())) {
      return existing;
    }
    final refreshed = await ref
        .read(aleraCloudApiProvider)
        .refreshSession(existing);
    return _replaceIfCurrent(
      refreshed,
      expectedRefreshToken: existing.refreshToken,
    );
  }

  Future<CloudAccountSession?> _replaceIfCurrent(
    CloudAccountSession replacement, {
    required String expectedRefreshToken,
  }) async {
    final current = await future;
    final existing = current
        .where((item) => item.account.id == replacement.account.id)
        .firstOrNull;
    if (existing == null || existing.refreshToken != expectedRefreshToken) {
      return existing;
    }
    await ref.read(cloudAccountRepositoryProvider).saveSession(replacement);
    state = AsyncData(_replace(current, replacement));
    return replacement;
  }

  Future<void> refreshAccount(String accountId) async {
    final session = await sessionForRequest(accountId);
    if (session == null) {
      return;
    }
    final profile = await ref
        .read(aleraCloudApiProvider)
        .accountStatus(session);
    final updated = session.copyWith(account: profile);
    await _replaceIfCurrent(
      updated,
      expectedRefreshToken: session.refreshToken,
    );
  }

  Future<void> removeFromThisPhone(String accountId) async {
    final current = await future;
    final session = current
        .where((item) => item.account.id == accountId)
        .firstOrNull;
    if (session == null) {
      return;
    }
    final api = ref.read(aleraCloudApiProvider);
    try {
      if (ref.read(aleraCloudConfigurationProvider).supportsHostedServices) {
        for (final runtimeId in session.subscriptions.keys) {
          await api.deleteSubscription(session: session, runtimeId: runtimeId);
        }
        await api.deletePushToken(session);
      }
      await api.revokeSession(session);
    } on AleraCloudException catch (error) {
      if (error.statusCode != 401) {
        rethrow;
      }
    }
    await ref.read(cloudAccountRepositoryProvider).removeSession(accountId);
    state = AsyncData(<CloudAccountSession>[
      for (final item in current)
        if (item.account.id != accountId) item,
    ]);
  }

  List<CloudAccountSession> _replace(
    List<CloudAccountSession> sessions,
    CloudAccountSession replacement,
  ) {
    return <CloudAccountSession>[
      replacement,
      for (final session in sessions)
        if (session.account.id != replacement.account.id) session,
    ];
  }
}

/// Coordinate from the caller, rather than making the account provider
/// depend on its own identity consumer (which depends on account sessions).
Future<void> redeemCloudEnrollment({
  required CloudAccountsController accounts,
  required RelayIdentityController identities,
  required AleraCloudConfiguration configuration,
  required String code,
}) async {
  final accountId = await accounts.redeemEnrollment(code);
  if (!configuration.supportsHostedServices) {
    await identities.requireIdentity(accountId);
  }
}
