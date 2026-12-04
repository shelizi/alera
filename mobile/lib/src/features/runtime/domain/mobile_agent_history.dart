import 'package:alera_mobile/src/core/json_payload_fields.dart';

class const MobileHistoryAccess({
  required final String workspaceId,
  required final String deviceId,
  required final bool enabled,
  final DateTime? expiresAt,
}) {
  factory fromJson(Map<String, Object?> json) {
    final enabled = json['enabled'];
    final expiresAt = DateTime.tryParse(json.optionalString('expiresAt') ?? '');
    if (enabled is! bool || (enabled && expiresAt == null)) {
      throw const FormatException('Invalid mobile history access response.');
    }
    return MobileHistoryAccess(
      workspaceId: json.requiredString('workspaceId'),
      deviceId: json.requiredString('deviceId'),
      enabled: enabled,
      expiresAt: expiresAt,
    );
  }
  bool get usable => enabled && expiresAt?.isAfter(DateTime.now()) == true;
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
  required final String workspaceId,
  required final List<MobileHistoryHit> items,
  final bool scanTruncated = false,
}) {
  factory fromJson(Map<String, Object?> json) {
    if (json['readOnly'] != true ||
        json['items'] is! List ||
        json.objectList('items').length > 100) {
      throw const FormatException('Invalid read-only history result.');
    }
    final workspaceId = json.requiredString('workspaceId');
    final items = <MobileHistoryHit>[
      for (final item in json.objectList('items'))
        MobileHistoryHit.fromJson(asJsonMap(item)),
    ];
    if (items.any((item) => item.source.workspaceId != workspaceId)) {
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
