import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';

const agentTitleCapability = 'aiTextAgentTitleV1';
const automaticTabTitleCapability = 'automaticTabTitleV1';

/// Whether the title came from Alera and not from the user or the program.
bool _namedByAlera(Map<String, Object?> payload) =>
    const {'generated', 'assigned'}.contains(payload['agentTitleSource']);

/// Whether the user gave the tab a name, which no work changes.
bool isTabNamedByUser(WorkspaceTabRecord tab) =>
    tab.kind == WorkspaceTabKind.terminal &&
    tab.payload[workspaceTabManualTitlePayloadKey] == true &&
    !_namedByAlera(tab.payload);

String agentTitleActionLabel(Map<String, Object?> payload) {
  if (isAgentTitleGenerating(payload)) {
    return 'Generating title...';
  }
  if (_namedByAlera(payload)) {
    return 'Regenerate Title';
  }
  return 'Generate Title';
}

bool isAgentTitleGenerating(Map<String, Object?> payload) =>
    payload['agentTitleStatus'] == 'generating';

class const AgentTitleService(final RuntimeHostClient client) {
  Future<bool> isAvailable() => _hostHas(agentTitleCapability);

  Future<bool> canUseAutomaticTitle() => _hostHas(automaticTabTitleCapability);

  Future<bool> _hostHas(String capability) async {
    final status = await client.runtimeRequest('status.get');
    return status is Map &&
        status['runtimeCapabilities'] is List &&
        (status['runtimeCapabilities'] as List).contains(capability);
  }

  Future<void> generate(WorkspaceTabRecord tab) async {
    await client.runtimeRequest('aiText.agentTitle.generate', <String, Object?>{
      'tabId': tab.id,
      'expectedConversationId': tab.payload['agentTitleConversationId'],
      'expectedRevision': tab.payload['agentTitleRevision'],
    }, const Duration(minutes: 11));
  }

  /// Gives up the name of the user, so the tab shows its work again.
  Future<void> useAutomaticTitle(WorkspaceTabRecord tab) async {
    await client.runtimeRequest('tab.useAutomaticTitle', <String, Object?>{
      'id': tab.id,
    });
  }
}
