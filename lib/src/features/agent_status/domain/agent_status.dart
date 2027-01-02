import 'package:alera/src/features/agent_profiles/domain/agent_descriptor_registry.dart';
import 'package:dart_mappable/dart_mappable.dart';

part 'agent_status.mapper.dart';

@MappableEnum()
enum AgentStatusState(this.key) {
  working('working'),
  waiting('waiting'),
  blocked('blocked'),
  done('done'),
  unknown('unknown');

  final String key;
}

@MappableEnum()
enum AgentType(this.key) {
  codex('codex'),
  claude('claude'),
  copilot('copilot'),
  cursor('cursor'),
  agy('agy'),
  opencode('opencode'),
  opencode2('opencode2'),
  pi('pi'),
  amp('amp'),
  grok('grok'),
  devin('devin'),
  fx('fx'),
  vibe('vibe');

  final String key;
}

/// The display name shown wherever the app refers to an agent adapter, e.g.
/// the new-tab menu, status dots, and settings labels.
String agentDisplayName(AgentType agentType) {
  return agentDescriptorFor(agentType).displayName;
}

class const AgentHookEvent({
  required this.terminalSessionId,
  required this.workspaceId,
  required this.tabId,
  required this.agentType,
  required this.payload,
  this.hookEventName,
  this.version,
}) {
  final String terminalSessionId;
  final String workspaceId;
  final String tabId;
  final AgentType agentType;
  final Map<String, Object?> payload;
  final String? hookEventName;
  final String? version;
}

/// Value equality matters here: the host snapshot rebuilds these on every
/// presence event, so without it no Riverpod short-circuit can fire and an
/// unchanged snapshot still rebuilds the sidebar.
@MappableClass()
class const AgentStatusEntry({
  required this.terminalSessionId,
  required this.workspaceId,
  required this.tabId,
  required this.agentType,
  required this.state,
  required this.prompt,
  required this.updatedAt,
  required this.stateStartedAt,
  this.toolName,
  this.toolInput,
  this.lastAssistantMessage,
  this.interrupted,
  this.contextOverview,
  this.awaitsConfirmation = false,
}) with AgentStatusEntryMappable {
  final String terminalSessionId;
  final String workspaceId;
  final String tabId;
  final AgentType agentType;
  final AgentStatusState state;
  final String prompt;
  final DateTime updatedAt;
  final DateTime stateStartedAt;
  final String? toolName;
  final String? toolInput;
  final String? lastAssistantMessage;
  final bool? interrupted;

  /// Local-only Hook-derived task overview; no tool inputs are stored here.
  final Map<String, dynamic>? contextOverview;

  /// A question card about this Agent waits for the user.
  final bool awaitsConfirmation;

  /// What the lists show, which counts an open card as waiting.
  AgentStatusState get shownState =>
      awaitsConfirmation ? AgentStatusState.waiting : state;
}
