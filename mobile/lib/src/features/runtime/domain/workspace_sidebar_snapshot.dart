import 'package:alera_mobile/src/features/runtime/domain/workspace_section_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_context.dart';
import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';

class const WorkspaceTagSummary({
  required final String id,
  required final String name,
  final String? color,
}) {
  factory fromJson(Map<String, Object?> json) {
    return WorkspaceTagSummary(
      id: json.requiredString('id'),
      name: json.requiredString('name'),
      color: json.optionalString('color'),
    );
  }
}

typedef MobileTerminalPinIdentity = ({
  String workspaceId,
  String tabId,
  String sessionId,
});

/// Missing or malformed catalogs must not be mistaken for an unpinned Host.
Set<MobileTerminalPinIdentity>? _parsePinnedTerminalTabs(Object? raw) {
  if (raw is! List) return null;
  final pins = <MobileTerminalPinIdentity>{};
  for (final item in raw) {
    if (item is! Map) return null;
    final workspace = item['workspaceId'];
    final tab = item['tabId'];
    final session = item['sessionId'];
    if (workspace is! String ||
        workspace.trim().isEmpty ||
        tab is! String ||
        tab.trim().isEmpty ||
        session is! String ||
        session.trim().isEmpty) {
      return null;
    }
    pins.add((workspaceId: workspace, tabId: tab, sessionId: session));
  }
  return Set.unmodifiable(pins);
}

class const AgentPresenceSummary({
  required final String terminalSessionId,
  required final String workspaceId,
  required final String tabId,
  required final String agentType,
  required final String state,
  final DateTime? stateStartedAt,
  final String? stateStartedAtRevision,
  final DateTime? updatedAt,
  final String prompt = '',
  final String? toolName,
  final String? toolInput,
  final String? lastAssistantMessage,
  final bool? interrupted,
  final bool steerAvailable = false,
  final MobileAgentContextOverview? contextOverview,

  /// A question card about this Agent waits for the user.
  final bool awaitsConfirmation = false,
}) {
  /// What the lists show, which counts an open card as waiting.
  String get shownState => awaitsConfirmation ? 'waiting' : state;

  MobileAgentContextOwner? get contextOwner {
    final conversation = contextOverview?.conversationId;
    if (conversation == null) return null;
    final owner = MobileAgentContextOwner(
      workspaceId: workspaceId,
      tabId: tabId,
      sessionId: terminalSessionId,
      conversationId: conversation,
    );
    return owner.valid ? owner : null;
  }

  /// Microseconds since 1970, or 0 when the Host did not say. The Host drops
  /// the nanoseconds in the same way when it keeps a finished turn.
  int get stateStartedMicroseconds =>
      (DateTime.tryParse(stateStartedAtRevision ?? '') ?? stateStartedAt)
          ?.microsecondsSinceEpoch ??
      0;

  MobileTerminalPinIdentity get terminalIdentity =>
      (workspaceId: workspaceId, tabId: tabId, sessionId: terminalSessionId);

  bool get canSteer =>
      steerAvailable &&
      state == 'done' &&
      interrupted != true &&
      agentType.trim().isNotEmpty &&
      stateStartedAtRevision != null &&
      DateTime.tryParse(stateStartedAtRevision!) != null &&
      contextOwner != null;

  bool get canInterrupt =>
      interrupted != true &&
      const {'working', 'waiting', 'blocked'}.contains(state) &&
      stateStartedAtRevision != null &&
      DateTime.tryParse(stateStartedAtRevision!) != null;

  factory fromJson(Map<String, Object?> json) {
    return AgentPresenceSummary(
      terminalSessionId: json.requiredString('handle'),
      workspaceId: json.requiredString('workspaceId'),
      tabId: json.requiredString('tabId'),
      agentType: json.optionalString('agentType') ?? 'unknown',
      state: json.optionalString('agentState') ?? 'done',
      stateStartedAt: DateTime.tryParse(
        json.optionalString('stateStartedAt') ?? '',
      )?.toUtc(),
      stateStartedAtRevision: json.optionalString('stateStartedAt'),
      updatedAt: DateTime.tryParse(json.optionalString('updatedAt') ?? '')
          ?.toUtc(),
      prompt: json.optionalString('prompt') ?? '',
      toolName: json.optionalString('toolName'),
      toolInput: json.optionalString('toolInput'),
      lastAssistantMessage: json.optionalString('lastAssistantMessage'),
      interrupted: json['interrupted'] as bool?,
      steerAvailable: json['canSteer'] == true,
      awaitsConfirmation: json['awaitsConfirmation'] == true,
      contextOverview: json['contextOverview'] is Map
          ? MobileAgentContextOverview.fromJson(
              json.mapValue('contextOverview'),
            )
          : null,
    );
  }
}

class const WorkspaceSidebarSnapshot({
  final List<WorkspaceSectionSummary> sections = const [],
  required final List<ProjectSummary> projects,
  required final List<WorkspaceSummary> workspaces,
  required final List<WorkspaceTagSummary> tags,
  required final Map<String, DateTime> activity,
  required final MobileViewPrefs viewPrefs,
  required final bool confirmWorkspaceRemoval,
  final String? defaultAgentProfileId,
  final List<AgentPresenceSummary> agentPresence =
      const <AgentPresenceSummary>[],
  final Map<String, int> terminalTabCountByWorkspaceId = const <String, int>{},
  final Set<MobileTerminalPinIdentity>? pinnedTerminalTabs,
}) {
  factory fromJson(Map<String, Object?> json) {
    final activity = <String, DateTime>{};
    for (final entry in json.mapValue('activity').entries) {
      final value = entry.value;
      if (value is String) {
        final parsed = DateTime.tryParse(value);
        if (parsed != null) {
          activity[entry.key] = parsed;
        }
      }
    }
    return WorkspaceSidebarSnapshot(
      sections: [
        for (final item in json.objectList('sections'))
          WorkspaceSectionSummary.fromJson(asJsonMap(item)),
      ],
      projects: <ProjectSummary>[
        for (final item in json.objectList('projects'))
          ProjectSummary.fromJson(asJsonMap(item)),
      ],
      workspaces: <WorkspaceSummary>[
        for (final item in json.objectList('workspaces'))
          WorkspaceSummary.fromJson(asJsonMap(item)),
      ],
      tags: <WorkspaceTagSummary>[
        for (final item in json.objectList('tags'))
          WorkspaceTagSummary.fromJson(asJsonMap(item)),
      ],
      activity: activity,
      viewPrefs: .fromRecordJson(json.mapValue('viewPrefs')),
      confirmWorkspaceRemoval:
          json.mapValue('runtimeSettings')['confirmWorkspaceRemoval'] != false,
      defaultAgentProfileId: json
          .mapValue('runtimeSettings')
          .optionalString('defaultAgentProfileId'),
      agentPresence: <AgentPresenceSummary>[
        for (final item in json.objectList('agentPresence'))
          AgentPresenceSummary.fromJson(asJsonMap(item)),
      ],
      pinnedTerminalTabs: _parsePinnedTerminalTabs(json['pinnedTerminalTabs']),
      terminalTabCountByWorkspaceId: <String, int>{
        for (final entry
            in json.mapValue('terminalTabCountByWorkspaceId').entries)
          if (entry.value is num) entry.key: (entry.value as num).toInt(),
      },
    );
  }
}
