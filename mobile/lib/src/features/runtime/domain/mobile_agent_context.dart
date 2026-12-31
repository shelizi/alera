import 'package:alera_mobile/src/core/json_payload_fields.dart';

/// Host activation identity, not a provider-native UUID or a file path.
class const MobileAgentContextOwner({
  required final String workspaceId,
  required final String tabId,
  required final String sessionId,
  required final String conversationId,
}) {
  factory fromJson(Map<String, Object?> json) => MobileAgentContextOwner(
    workspaceId: json.requiredString('workspaceId'),
    tabId: json.requiredString('tabId'),
    sessionId: json.requiredString('sessionId'),
    conversationId: json.requiredString('conversationId'),
  );

  bool get valid => [
    workspaceId,
    tabId,
    sessionId,
    conversationId,
  ].every((value) => value.trim().isNotEmpty && value.length <= 256);

  bool matches(MobileAgentContextOwner other) =>
      workspaceId == other.workspaceId &&
      tabId == other.tabId &&
      sessionId == other.sessionId &&
      conversationId == other.conversationId;

  Map<String, Object?> toJson() => {
    'workspaceId': workspaceId,
    'tabId': tabId,
    'sessionId': sessionId,
    'conversationId': conversationId,
  };
}

class const MobileAgentContextMilestone({
  required final String kind,
  required final String text,
  required final String at,
  final String? summary,
}) {
  factory fromJson(Map<String, Object?> json) => MobileAgentContextMilestone(
    kind: json.requiredString('kind'),
    text: json.requiredString('text'),
    at: json.requiredString('at'),
    summary: json.optionalString('summary'),
  );

  /// English name of the kind, translated where it is drawn.
  String get label => switch (kind) {
    'goal' => 'Goal',
    'instruction' => 'Instruction',
    'report' => 'Report',
    _ => 'Update',
  };
}

class const MobileAgentContextOverview({
  final String goal = '',
  final String initialGoal = '',
  final String currentFocus = '',
  final String progress = '',
  final String? overallSummary,
  final String? reportSummary,
  final String? conversationId,
  final List<MobileAgentContextMilestone> timeline = const [],
}) {
  factory fromJson(Map<String, Object?> json) => MobileAgentContextOverview(
    goal: json.optionalString('goal') ?? '',
    initialGoal: json.optionalString('initialGoal') ?? '',
    currentFocus: json.optionalString('currentFocus') ?? '',
    progress: json.optionalString('progress') ?? '',
    overallSummary: json.optionalString('overallSummary'),
    reportSummary: json.optionalString('reportSummary'),
    conversationId: json.optionalString('conversationId'),
    timeline: List.unmodifiable([
      for (final item in json.objectList('timeline').take(16))
        if (item is Map) MobileAgentContextMilestone.fromJson(asJsonMap(item)),
    ]),
  );

  bool get hasReport => timeline.any((item) => item.kind == 'report');
  bool get isEmpty =>
      goal.isEmpty &&
      progress.isEmpty &&
      timeline.isEmpty &&
      (overallSummary ?? '').isEmpty &&
      (reportSummary ?? '').isEmpty;
}

class const MobileAgentSummaryJob({
  required final String requestId,
  required final String reportAt,
  required final bool overall,
}) {
  factory fromJson(Map<String, Object?> json) => MobileAgentSummaryJob(
    requestId: json.requiredString('requestId'),
    reportAt: json.requiredString('reportAt'),
    overall: json['overall'] == true,
  );
}

class const MobileAgentSummaryResult({
  required final String requestId,
  required final String status,
  required final String message,
}) {
  factory fromJson(Map<String, Object?> json) => MobileAgentSummaryResult(
    requestId: json.requiredString('requestId'),
    status: json.requiredString('status'),
    message: json.optionalString('message') ?? '',
  );
}

class const MobileAgentContextSnapshot({
  required final MobileAgentContextOwner owner,
  required final MobileAgentContextOverview overview,
  final String? summaryGuard,
  final List<MobileAgentSummaryJob> jobs = const [],
  final List<MobileAgentSummaryResult> results = const [],
}) {
  factory fromJson(Map<String, Object?> json) {
    final owner = MobileAgentContextOwner.fromJson(json.mapValue('owner'));
    final guard = json.optionalString('summaryGuard');
    if (!owner.valid ||
        json['readOnly'] != true ||
        json['fromHistory'] != false ||
        (guard != null &&
            (guard.length != 64 || RegExp(r'[^0-9a-f]').hasMatch(guard))) ||
        json['contextOverview'] is! Map) {
      throw const FormatException('Invalid scoped Agent Context response.');
    }
    return MobileAgentContextSnapshot(
      owner: owner,
      overview: MobileAgentContextOverview.fromJson(
        json.mapValue('contextOverview'),
      ),
      summaryGuard: guard,
      jobs: List.unmodifiable([
        for (final item in json.objectList('summaryJobs').take(64))
          if (item is Map) MobileAgentSummaryJob.fromJson(asJsonMap(item)),
      ]),
      results: List.unmodifiable([
        for (final item in json.objectList('summaryResults').take(64))
          if (item is Map) MobileAgentSummaryResult.fromJson(asJsonMap(item)),
      ]),
    );
  }
}
