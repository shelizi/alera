import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';

/// What a Host answers to a greeting of a device it has revoked.
const hostRevokedMessage = 'mobile device has been revoked';

/// A revoked device is seldom taken back, so it is not asked about often.
const revokedRetryDelay = Duration(minutes: 5);

/// Only an answer that names this device as revoked. Silence, a lost
/// connection or a cloud outage say nothing about it.
bool isDeviceRevocation(Object error) => switch (error) {
  StateError(:final message) => message.contains(hostRevokedMessage),
  AleraCloudException(:final code) => code == 'mobile_device_revoked',
  _ => false,
};

/// The account server does not let this phone use the relay: it was never
/// approved, or no longer is. Approving it again brings the Host back.
class RelayAccessDenied({
  /// The phone also has a direct pairing with this Host, which may still stand.
  required final bool pairedDirectly,
}) implements Exception {
  @override
  String toString() => 'This phone has no relay access to the host.';
}

const _relayDisabled = 'relay_disabled';

/// A grant refusal does not say whose side it is: a self-hosted server answers
/// `runtime_unavailable` for an unapproved phone and for a Host that is off,
/// and `relay_disabled` also when a key changed while the grant was made. Only
/// discovery refuses because of the calling phone alone.
Future<bool> isPhoneRefusedByRelay(
  Object error,
  Future<void> Function() discover,
) async {
  if (error is! AleraCloudException ||
      (error.code != _relayDisabled && error.code != 'runtime_unavailable')) {
    return false;
  }
  try {
    await discover();
    return false;
  } on AleraCloudException catch (refusal) {
    return refusal.code == _relayDisabled;
  } on Object {
    return false;
  }
}

/// The account server takes neither the access nor the refresh token any more:
/// the sign-in expired or the phone was removed, and it does not say which.
class AccountSignInRequired implements Exception {
  @override
  String toString() => 'Sign in to the account again.';
}

/// An expired access token is ordinary, so only a refused refresh counts.
Future<bool> isSignInRefused(
  Object error,
  Future<void> Function() refresh,
) async {
  if (error is! AleraCloudException || error.statusCode != 401) return false;
  try {
    await refresh();
    return false;
  } on AleraCloudException catch (refusal) {
    return refusal.statusCode == 401;
  } on Object {
    return false;
  }
}
