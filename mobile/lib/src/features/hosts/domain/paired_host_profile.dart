import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_device_credentials.dart';
import 'package:alera_mobile/src/features/hosts/domain/pairing_endpoint_rules.dart';
import 'package:alera_mobile/src/features/hosts/domain/pairing_offer.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';

class const PairedHostProfile({
  required final String id,
  required final String displayName,
  required final String endpoint,
  required final String runtimeId,
  required final String deviceId,
  required final DateTime pairedAt,
  final String? serverPublicKeyB64,
  final String? endpointNetwork,
  final String? serverCertificateSha256,
  this.alias,
  final bool isRemote = false,
  final String? accountId,
  final bool discoveryStale = false,
  final DateTime? discoveredAt,
}) {
  /// Local, user-chosen name for this host. Never sent to the runtime; the
  /// desktop keeps advertising its own host name.
  final String? alias;

  PairedHostProfile withDiscovery({required bool stale, DateTime? at}) =>
      PairedHostProfile(
        id: id,
        displayName: displayName,
        endpoint: endpoint,
        runtimeId: runtimeId,
        deviceId: deviceId,
        pairedAt: pairedAt,
        serverPublicKeyB64: serverPublicKeyB64,
        endpointNetwork: endpointNetwork,
        serverCertificateSha256: serverCertificateSha256,
        alias: alias,
        isRemote: isRemote,
        accountId: accountId,
        discoveryStale: stale,
        discoveredAt: at ?? discoveredAt,
      );

  String get effectiveName => alias ?? displayName;

  PairedHostProfile withAlias(String? alias) {
    return PairedHostProfile(
      id: id,
      displayName: displayName,
      endpoint: endpoint,
      runtimeId: runtimeId,
      deviceId: deviceId,
      pairedAt: pairedAt,
      serverPublicKeyB64: serverPublicKeyB64,
      endpointNetwork: endpointNetwork,
      serverCertificateSha256: serverCertificateSha256,
      alias: alias,
      isRemote: isRemote,
      accountId: accountId,
      discoveryStale: discoveryStale,
      discoveredAt: discoveredAt,
    );
  }

  PairedHostProfile withDisplayName(String displayName) {
    return PairedHostProfile(
      id: id,
      displayName: displayName,
      endpoint: endpoint,
      runtimeId: runtimeId,
      deviceId: deviceId,
      pairedAt: pairedAt,
      serverPublicKeyB64: serverPublicKeyB64,
      endpointNetwork: endpointNetwork,
      serverCertificateSha256: serverCertificateSha256,
      alias: alias,
      isRemote: isRemote,
      accountId: accountId,
      discoveryStale: discoveryStale,
      discoveredAt: discoveredAt,
    );
  }

  PairedHostProfile withCloudAccount(String cloudAccountId) {
    return PairedHostProfile(
      id: id,
      displayName: displayName,
      endpoint: endpoint,
      runtimeId: runtimeId,
      deviceId: deviceId,
      pairedAt: pairedAt,
      serverPublicKeyB64: serverPublicKeyB64,
      endpointNetwork: endpointNetwork,
      serverCertificateSha256: serverCertificateSha256,
      alias: alias,
      isRemote: isRemote,
      accountId: cloudAccountId,
      discoveryStale: discoveryStale,
      discoveredAt: discoveredAt,
    );
  }

  factory fromCloudRuntime(String accountId, CloudRuntimeProfile runtime) {
    return PairedHostProfile(
      id: runtime.id,
      displayName: runtime.name,
      endpoint: 'relay://${runtime.id}',
      runtimeId: runtime.id,
      deviceId: '',
      serverPublicKeyB64: runtime.relayPublicKey,
      pairedAt: runtime.lastSeenAt,
      isRemote: true,
      accountId: accountId,
    );
  }

  factory fromPairingResult(
    PairingOffer offer,
    PairedDeviceCredentials credentials,
  ) {
    // A pair response from a different runtime than the offer promised means
    // the endpoint reached the wrong host (for example a non-tailnet CGNAT
    // address); refuse to store credentials for it.
    if (credentials.runtimeId != offer.runtimeId) {
      throw const FormatException(
        'Pairing response runtime ID does not match the offer',
      );
    }
    return PairedHostProfile(
      id: offer.runtimeId,
      displayName: offer.hostName,
      endpoint: offer.endpoint,
      runtimeId: credentials.runtimeId,
      deviceId: credentials.deviceId,
      serverPublicKeyB64: offer.serverPublicKeyB64,
      endpointNetwork: offer.endpointNetwork,
      serverCertificateSha256: offer.serverCertificateSha256,
      pairedAt: DateTime.now().toUtc(),
    );
  }

  factory fromJson(Map<String, Object?> json) {
    final isRemote = json['isRemote'] == true;
    final endpoint = json.requiredString('endpoint');
    final endpointNetwork = json.optionalString('endpointNetwork');
    final serverCertificateSha256 = json.optionalString(
      'serverCertificateSha256',
    );
    if (!isRemote) {
      validatePairingEndpoint(
        endpoint,
        endpointNetwork: endpointNetwork,
        serverCertificateSha256: serverCertificateSha256,
      );
    }
    return PairedHostProfile(
      id: json.requiredString('id'),
      displayName: json.requiredString('displayName'),
      endpoint: endpoint,
      runtimeId: json.requiredString('runtimeId'),
      deviceId: json.requiredString('deviceId'),
      serverPublicKeyB64: json.optionalString('serverPublicKeyB64'),
      endpointNetwork: endpointNetwork,
      serverCertificateSha256: serverCertificateSha256,
      pairedAt: DateTime.parse(json.requiredString('pairedAt')),
      alias: json.optionalString('alias'),
      isRemote: isRemote,
      accountId: json.optionalString('accountId'),
    );
  }

  Map<String, Object?> toJson() {
    return <String, Object?>{
      'id': id,
      'displayName': displayName,
      'endpoint': endpoint,
      'runtimeId': runtimeId,
      'deviceId': deviceId,
      'serverPublicKeyB64': serverPublicKeyB64,
      'endpointNetwork': ?endpointNetwork,
      'serverCertificateSha256': ?serverCertificateSha256,
      'pairedAt': pairedAt.toUtc().toIso8601String(),
      'alias': ?alias,
      'isRemote': isRemote,
      'accountId': ?accountId,
    };
  }
}
