import 'package:alera/src/features/agent_profiles/domain/agent_descriptor_registry.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/workbench/application/agent_context_recovery.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';

/// The Agent to draw for a running terminal session. For icons only: it never
/// authorizes navigation, input or notifications.
typedef TerminalAgentIdentity = ({
  String workspaceId,
  String tabId,
  AgentType agentType,
});

final _typesByKey = <String, AgentType>{
  for (final type in AgentType.values) type.key: type,
};

AgentType? _agentTypeOf(Object? key) => key is! String
    ? null
    : _typesByKey[key] ?? _typesByKey[canonicalAgentKey(key)];

/// Identities by session from an `orchestration.terminals` reply, or null when
/// the reply is not a list of terminals. Older Hosts only send `agentType`.
Map<String, TerminalAgentIdentity>? decodeTerminalAgentIdentities(
  Object? reply,
) {
  if (reply is! Map || reply['items'] is! List) return null;
  final identities = <String, TerminalAgentIdentity>{};
  for (final item in (reply['items'] as List).whereType<Map>()) {
    final sessionId = item['handle'];
    final workspaceId = item['workspaceId'];
    final tabId = item['tabId'];
    final agentType = _agentTypeOf(
      item['displayAgentType'] ?? item['agentType'],
    );
    if (item['running'] != true ||
        sessionId is! String ||
        workspaceId is! String ||
        tabId is! String ||
        agentType == null) {
      continue;
    }
    identities[sessionId] = (
      workspaceId: workspaceId,
      tabId: tabId,
      agentType: agentType,
    );
  }
  return identities;
}

/// Which Agent [tab] holds when no live status says so: the one the Host sees
/// in its running terminal, else the one the tab was opened for. Null for a
/// plain terminal.
AgentType? displayAgentTypeForTab(
  WorkspaceTabRecord tab,
  Map<String, TerminalAgentIdentity> identities,
) {
  if (tab.kind != WorkspaceTabKind.terminal) return null;
  final running = identities[tab.terminalSessionId];
  if (running != null &&
      running.tabId == tab.id &&
      running.workspaceId == tab.workspaceId) {
    return running.agentType;
  }
  return _agentTypeOf(agentContextProviderForTab(tab));
}
