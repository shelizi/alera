import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_agent_type_filter_store.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_agent_type_filter_provider.g.dart';

@Riverpod(keepAlive: true)
AgentTypeFilterStore mobileAgentTypeFilterStore(Ref ref) =>
    LocalAgentTypeFilterStore();

@Riverpod(keepAlive: true)
AgentTypeFilterController mobileAgentTypeFilter(Ref ref) {
  final controller = AgentTypeFilterController(
    store: ref.watch(mobileAgentTypeFilterStoreProvider),
  );
  ref.onDispose(controller.dispose);
  return controller;
}
