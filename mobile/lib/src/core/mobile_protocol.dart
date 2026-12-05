/// RPC wire versions are independent of the desktop and app release versions.
/// Keep the legacy hello value at the oldest supported protocol so old Hosts
/// that ignore the range can still authenticate. Expand only after both wire
/// encoders/decoders actually support the additional version.
const int aleraMobileMinProtocolVersion = 1;
const int aleraMobileMaxProtocolVersion = 1;
const int aleraMobileProtocolVersion = aleraMobileMinProtocolVersion;

/// The QR envelope schema has its own lifecycle, separate from RPC versions.
const int aleraMobilePairingFormatVersion = 1;

const mobileHelloProtocolFields = <String, Object?>{
  'protocolVersion': aleraMobileProtocolVersion,
  'minProtocolVersion': aleraMobileMinProtocolVersion,
  'maxProtocolVersion': aleraMobileMaxProtocolVersion,
};

/// Validate the authenticated Host's selected wire version before using its
/// capabilities. A legacy reply without range metadata uses the baseline.
/// Explicit incompatible or malformed versions are never silently accepted.
int negotiatedMobileProtocolVersion(
  Map<String, Object?> payload, {
  int clientMin = aleraMobileMinProtocolVersion,
  int clientMax = aleraMobileMaxProtocolVersion,
}) {
  final hasRange =
      payload.containsKey('minProtocolVersion') ||
      payload.containsKey('maxProtocolVersion');
  final rawVersion = payload['protocolVersion'];
  final version = !payload.containsKey('protocolVersion') && !hasRange
      ? clientMin
      : rawVersion;
  if (clientMin < 1 ||
      clientMax < clientMin ||
      version is! int ||
      version < clientMin ||
      version > clientMax) {
    throw const FormatException('No compatible mobile RPC protocol version');
  }
  if (hasRange) {
    final hostMin = payload['minProtocolVersion'];
    final hostMax = payload['maxProtocolVersion'];
    if (hostMin is! int ||
        hostMax is! int ||
        hostMin < 1 ||
        hostMax < hostMin ||
        version < hostMin ||
        version > hostMax) {
      throw const FormatException('Invalid mobile RPC protocol negotiation');
    }
    final highest = clientMax < hostMax ? clientMax : hostMax;
    if (version != highest) {
      throw const FormatException('Unexpected negotiated mobile RPC version');
    }
  }
  return version;
}

const String mobileCloudEnrollmentCapability = 'mobileCloudEnrollmentV1';
const String mobilePromptImageUploadCapability = 'mobilePromptImageUploadV1';
const String automationsCapability = 'automationsV1';
const String aiDictationCapability = 'aiDictationV1';
const String aiDictationModelsCapability = 'aiDictationModelsV2';
const String aiDictationBackendsCapability = 'aiDictationBackendsV3';
const String remoteAiDictationCapability = 'aiDictationRemoteProvidersV1';
