import 'dart:async';

import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_accounts_controller.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/runtime/application/remote_runtime_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/connection_attempt.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_retry_policy.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_revocation.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

class HostConnectionClientFactory({
  required final Ref ref,
  required final String hostId,

  /// Three round trips have to fit. Short at first, so the relay is not kept
  /// waiting, and too short for a slow path that is the only one.
  final Duration directTimeout = const Duration(seconds: 3),
}) {
  Future<MobileRuntimeClient> openWithin(ConnectionAttempt attempt) async {
    final hosts = await ref.read(pairedHostsControllerProvider.future);
    attempt.check();
    final host = hosts.where((host) => host.id == hostId).firstOrNull;
    if (host != null) {
      try {
        return await _openPairedClient(host);
      } on Object catch (error, stackTrace) {
        if (!isRelayFallbackTransportFailure(error)) {
          rethrow;
        }
        final accountId = await _findRemoteAccountId();
        attempt.check();
        if (accountId == null) {
          Error.throwWithStackTrace(error, stackTrace);
        }
        try {
          return await _openThroughRelay(accountId, pairedDirectly: true);
        } on Object catch (relayError, relayStackTrace) {
          if (isRetryableHostFailure(relayError) ||
              isDeviceRevocation(relayError) ||
              relayError is RelayAccessDenied ||
              relayError is AccountSignInRequired ||
              relayError is RuntimeConnectionReplaced) {
            rethrow;
          }
          // The detour is closed, but the direct path only failed for now.
          Logger('HostConnectionClientFactory').warning(
            'relay refused host $hostId; waiting for the direct path',
            relayError,
            relayStackTrace,
          );
          Error.throwWithStackTrace(error, stackTrace);
        }
      }
    }
    final accountId = await _findRemoteAccountId();
    attempt.check();
    if (accountId == null) {
      throw StateError('Host is not paired or available remotely.');
    }
    return _openThroughRelay(accountId, pairedDirectly: false);
  }

  Future<MobileRuntimeClient> _openThroughRelay(
    String accountId, {
    required bool pairedDirectly,
  }) async {
    try {
      return await connectRuntimeThroughRelay(ref, accountId, hostId);
    } on AleraCloudException catch (error) {
      final accounts = ref.read(cloudAccountsControllerProvider.notifier);
      final signedOut = await isSignInRefused(
        error,
        () => accounts.sessionForRequest(
          accountId,
          refreshWithin: const Duration(days: 36500),
        ),
      );
      if (signedOut) throw AccountSignInRequired();
      final refused = await isPhoneRefusedByRelay(
        error,
        () => accounts.discoverRuntimes(accountId),
      );
      if (!refused) rethrow;
      throw RelayAccessDenied(pairedDirectly: pairedDirectly);
    }
  }

  Future<String?> _findRemoteAccountId() async {
    // A Host unknown at the start would otherwise stay unknown until the app
    // comes back from the background.
    final hosts = await ref
        .read(availableHostsProvider.notifier)
        .completeDiscovery();
    return hosts
        .where((host) => host.runtimeId == hostId)
        .firstOrNull
        ?.accountId;
  }

  Future<MobileRuntimeClient> _openPairedClient(PairedHostProfile host) async {
    final attempt = ConnectionAttempt.current;
    final deviceToken = await ref
        .read(hostRepositoryProvider)
        .readDeviceToken(hostId);
    attempt?.check();
    if (deviceToken == null || deviceToken.trim().isEmpty) {
      throw StateError('Device token is missing.');
    }
    final cloudDeviceId = await ref
        .read(cloudAccountRepositoryProvider)
        .getOrCreateInstallationId();
    attempt?.check();
    final client = await MobileRuntimeClient.connect(
      host.endpoint,
      connectTimeout: directTimeout,
      endpointNetwork: host.endpointNetwork,
      serverCertificateSha256: host.serverCertificateSha256,
    );
    if (attempt != null) {
      unawaited(attempt.cancelled.then((_) => client.dispose()));
    }
    try {
      final hello = await client.authenticate(
        deviceId: host.deviceId,
        deviceToken: deviceToken,
        cloudDeviceId: cloudDeviceId,
      );
      unawaited(
        ref
            .read(pairedHostsControllerProvider.notifier)
            .followHostName(host.id, hello['hostName']),
      );
    } on Object {
      await client.dispose();
      rethrow;
    }
    return client;
  }
}
