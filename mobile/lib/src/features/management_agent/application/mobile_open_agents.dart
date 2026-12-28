import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/features/management_agent/domain/mobile_management_policy.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_open_agents.g.dart';

/// The open Agents of a Host for the menus of their tabs. Null with an older
/// Host, and for a phone that may not add them to the group chat.
@riverpod
Future<ManagementRoomAgents?> mobileOpenAgents(Ref ref, String hostId) async {
  final Object client = await ref.watch(workspaceClientProvider(hostId).future);
  if (client is! MobileRuntimeClient ||
      !client.runtimeCapabilities.contains(mobileRoomsCapability)) {
    return null;
  }
  final access = verifiedMobileManagementAccess(
    await client.request(
      'mobile.management.access',
      const {},
      const Duration(seconds: 10),
    ),
  );
  if (!ref.mounted || !mobileManagementAllows(access, 'followRoomAgent')) {
    return null;
  }
  final agents = ManagementRoomAgents(
    ManagementAgentClient.mobile(client.request),
    client.events.where((event) => event.name == 'roomAgentsChanged'),
  );
  ref.onDispose(agents.dispose);
  return agents;
}
