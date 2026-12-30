import 'package:alera/src/features/workbench/infra/agent_type_filter_store.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'agent_type_filter_provider.g.dart';

@Riverpod(keepAlive: true)
AgentTypeFilterStore agentTypeFilterStore(Ref ref) =>
    FileAgentTypeFilterStore();

@Riverpod(keepAlive: true)
AgentTypeFilterController agentTypeFilter(Ref ref) {
  final controller = AgentTypeFilterController(
    store: ref.watch(agentTypeFilterStoreProvider),
  );
  ref.onDispose(controller.dispose);
  return controller;
}
