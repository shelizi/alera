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
