// The management UI subscribes directly to the shared controller; Riverpod
// owns its lifetime through this non-listenable handle.

import 'package:alera/src/features/workbench/infra/agent_type_filter_store.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'agent_type_filter_provider.g.dart';

final class AgentTypeFilterHandle {
  const AgentTypeFilterHandle(this.controller);

  final AgentTypeFilterController controller;
}

@Riverpod(keepAlive: true)
AgentTypeFilterStore agentTypeFilterStore(Ref ref) =>
    FileAgentTypeFilterStore();

@Riverpod(keepAlive: true)
AgentTypeFilterHandle agentTypeFilter(Ref ref) {
  final controller = AgentTypeFilterController(
    store: ref.watch(agentTypeFilterStoreProvider),
  );
  ref.onDispose(controller.dispose);
  return AgentTypeFilterHandle(controller);
}
