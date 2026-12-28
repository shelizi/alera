import 'dart:async';

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'management_open_agents.g.dart';

/// Whether the open Agents report to the group chat. Null until
/// [managementOpenAgentsSync] follows a Host, so nothing here talks to one.
@Riverpod(keepAlive: true)
class ManagementOpenAgents extends _$ManagementOpenAgents {
  @override
  ManagementRoomAgents? build() => null;

  void follow(ManagementRoomAgents? agents) => state = agents;
}

@Riverpod(keepAlive: true)
void managementOpenAgentsSync(Ref ref) {
  final host = ref.watch(runtimeHostClientProvider);
  final agents = ManagementRoomAgents(
    ManagementAgentClient(host.runtimeRequest),
    managementAgentChanges(host),
  );
  var disposed = false;
  unawaited(
    Future<void>.value().then((_) {
      if (!disposed) {
        ref.read(managementOpenAgentsProvider.notifier).follow(agents);
      }
    }),
  );
  ref.onDispose(() {
    disposed = true;
    agents.dispose();
  });
}

/// Says that an Agent was opened, closed, added to the group chat, or does
/// something else.
Stream<Object?> managementAgentChanges(RuntimeHostClient host) =>
    host.runtimeEvents.where(
      (event) =>
          event.name == 'roomAgentsChanged' ||
          event.name == aleraRuntimeHostConnectedEvent,
    );
