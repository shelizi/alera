import 'dart:math';

import 'package:alera_mobile/src/core/json_payload_fields.dart';

class const MobileHistoryAccess({
  final String? workspaceId,
  required final String deviceId,
  required final bool enabled,
  final DateTime? expiresAt,
  final bool resumeEnabled = false,
  final bool pairedDevice = false,
}) {
  factory fromJson(Map<String, Object?> json) {
    final enabled = json['enabled'];
    final expiresAt = DateTime.tryParse(json.optionalString('expiresAt') ?? '');
    final pairedDevice = json['authorization'] == 'pairedDevice';
    if (enabled is! bool || (enabled && !pairedDevice && expiresAt == null)) {
      throw const FormatException('Invalid mobile history access response.');
    }
    return MobileHistoryAccess(
      workspaceId: json.optionalString('workspaceId'),
      pairedDevice: pairedDevice,
      deviceId: json.requiredString('deviceId'),
      enabled: enabled,
      expiresAt: expiresAt,
      resumeEnabled: enabled && json['resumeEnabled'] == true,
    );
  }
  bool get usable =>
      enabled && (pairedDevice || expiresAt?.isAfter(DateTime.now()) == true);
}

class const MobileHistorySource({
  required final String workspaceId,
  required final String projectId,
  required final String provider,
  required final String accountId,
  required final String providerSessionId,
}) {
  factory fromJson(Map<String, Object?> json) {
    final value = MobileHistorySource(
      workspaceId: json.requiredString('workspaceId'),
      projectId: json.requiredString('projectId'),
      provider: json.requiredString('provider'),
      accountId: json.requiredString('accountId'),
      providerSessionId: json.requiredString('providerSessionId'),
    );
    if (!value.valid) {
      throw const FormatException('Invalid native history source.');
    }
    return value;
  }
  bool get valid =>
      const {'claude', 'codex'}.contains(provider) &&
      [
        workspaceId,
        projectId,
      ].every((id) => id.trim().isNotEmpty && id.length <= 256) &&
      accountId.length == 64 &&
      !RegExp(r'[^0-9a-f]').hasMatch(accountId) &&
      providerSessionId.length == 36 &&
      !RegExp(r'[^0-9a-f-]').hasMatch(providerSessionId) &&
      [8, 13, 18, 23].every((index) => providerSessionId[index] == '-') &&
      providerSessionId.replaceAll('-', '').length == 32;
  String get accountLabel => 'Account ${accountId.substring(0, 8)}';

  Map<String, Object?> toJson() => {
    'workspaceId': workspaceId,
    'projectId': projectId,
    'provider': provider,
    'accountId': accountId,
    'providerSessionId': providerSessionId,
  };
  bool matches(MobileHistorySource other) =>
      workspaceId == other.workspaceId &&
      projectId == other.projectId &&
      provider == other.provider &&
      accountId == other.accountId &&
      providerSessionId == other.providerSessionId;
}

class const MobileHistoryLocation({
  required final MobileHistorySource source,
  final String? tabId,
  final String? sessionId,
  final String? conversationId,
  final String? title,
}) {
  bool get found =>
      tabId != null && sessionId != null && conversationId != null;

  factory fromJson(Map<String, Object?> json, {bool resume = false}) {
    final source = MobileHistorySource.fromJson(json.mapValue('owner'));
    final found = resume ? json['confirmed'] : json['found'];
    if (found is! bool ||
        (resume ? found != true : json['noAgentStarted'] != true)) {
      throw const FormatException('Invalid history recovery acknowledgement.');
    }
    if (!found) {
      if (json['tabId'] != null ||
          json['sessionId'] != null ||
          json['conversationId'] != null) {
        throw const FormatException('Unexpected historical Tab identity.');
      }
      return MobileHistoryLocation(source: source);
    }
    final tab = json.requiredString('tabId');
    final session = json.requiredString('sessionId');
    final conversation = json.requiredString('conversationId');
    if (tab.trim().isEmpty ||
        session.trim().isEmpty ||
        conversation.trim().isEmpty) {
      throw const FormatException('Incomplete recovered Tab identity.');
    }
    return MobileHistoryLocation(
      source: source,
      tabId: tab,
      sessionId: session,
      conversationId: conversation,
      title: json.optionalString('title'),
    );
  }
}

class const MobileHistoryResumeRequest({
  required final MobileHistorySource source,
  required final String profileId,
  required final String mutationId,
}) {
  factory create(MobileHistorySource source, String profileId) {
    // RFC 4122 v4 UUID generated once, then retained for every retry.
    final random = Random.secure();
    final bytes = List<int>.generate(16, (_) => random.nextInt(256));
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    final hex = bytes
        .map((byte) => byte.toRadixString(16).padLeft(2, '0'))
        .join();
    return MobileHistoryResumeRequest(
      source: source,
      profileId: profileId,
      mutationId:
          '${hex.substring(0, 8)}-${hex.substring(8, 12)}-${hex.substring(12, 16)}-${hex.substring(16, 20)}-${hex.substring(20)}',
    );
  }
  Map<String, Object?> toJson() => {
    ...source.toJson(),
    'profileId': profileId,
    'clientMutationId': mutationId,
    'confirmResume': true,
    'confirmProviderAccount': true,
  };
}

class const MobileHistoryHit({
  required final MobileHistorySource source,
  required final String title,
  final String goal = '',
  final int? updatedAtMs,
  final String? matchField,
}) {
  factory fromJson(Map<String, Object?> json) => MobileHistoryHit(
    source: MobileHistorySource.fromJson(json),
    title: json.optionalString('title') ?? 'Historical session',
    goal: json.optionalString('goal') ?? '',
    updatedAtMs: json['updatedAtMs'] as int?,
    matchField: json.optionalString('matchField'),
  );
}

class const MobileHistorySearchResult({
  final String? workspaceId,
  required final List<MobileHistoryHit> items,
  final bool scanTruncated = false,
}) {
  factory fromJson(Map<String, Object?> json) {
    if (json['readOnly'] != true ||
        json['items'] is! List ||
        json.objectList('items').length > 100) {
      throw const FormatException('Invalid read-only history result.');
    }
    final workspaceId = json.optionalString('workspaceId');
    final items = <MobileHistoryHit>[
      for (final item in json.objectList('items'))
        MobileHistoryHit.fromJson(asJsonMap(item)),
    ];
    if (workspaceId != null &&
        items.any((item) => item.source.workspaceId != workspaceId)) {
      throw StateError('History result escaped its workspace scope.');
    }
    return MobileHistorySearchResult(
      workspaceId: workspaceId,
      items: List.unmodifiable(items),
      scanTruncated: json['scanTruncated'] == true,
    );
  }
}

class const MobileHistoryMessage({
  required final String role,
  required final String text,
  final String? timestamp,
}) {
  factory fromJson(Map<String, Object?> json) {
    final role = json.requiredString('role');
    if (!const {'user', 'assistant'}.contains(role)) {
      throw const FormatException('Invalid visible history message.');
    }
    return MobileHistoryMessage(
      role: role,
      text: json.requiredString('text'),
      timestamp: json.optionalString('timestamp'),
    );
  }
}

class const MobileHistoryPage({
  required final MobileHistorySource source,
  required final List<MobileHistoryMessage> messages,
  final int? nextBefore,
}) {
  factory fromJson(Map<String, Object?> json) {
    final page = json.mapValue('page');
    final cursor = page['nextBefore'];
    if (page['readOnly'] != true ||
        page['source'] != 'nativeProvider' ||
        page['messages'] is! List ||
        page.objectList('messages').length > 60 ||
        page['hasMore'] is! bool ||
        (cursor != null && (cursor is! int || cursor <= 0)) ||
        (page['hasMore'] == true) != (cursor != null)) {
      throw const FormatException('Invalid historical message page.');
    }
    return MobileHistoryPage(
      source: MobileHistorySource.fromJson(json.mapValue('owner')),
      messages: List.unmodifiable([
        for (final item in page.objectList('messages'))
          MobileHistoryMessage.fromJson(asJsonMap(item)),
      ]),
      nextBefore: cursor as int?,
    );
  }
}
