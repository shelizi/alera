import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_web/src/features/workbench/infra/agent_type_filter_store.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'web_agent_type_filter_provider.g.dart';

@Riverpod(keepAlive: true)
AgentTypeFilterStore webAgentTypeFilterStore(Ref ref) =>
    createAgentTypeFilterStore();

@Riverpod(keepAlive: true)
AgentTypeFilterController webAgentTypeFilter(Ref ref) {
  final controller = AgentTypeFilterController(
    store: ref.watch(webAgentTypeFilterStoreProvider),
  );
  ref.onDispose(controller.dispose);
  return controller;
}
