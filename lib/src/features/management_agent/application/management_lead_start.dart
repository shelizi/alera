import 'dart:async';

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'management_lead_start.g.dart';

/// The lead of the group chat is there from the start of the app. A new Host
/// is looked at again, because it may be another one.
@Riverpod(keepAlive: true)
void managementLeadStart(Ref ref) {
  final host = ref.watch(runtimeHostClientProvider);
  final starter = ManagementLeadStarter(
    ManagementAgentClient(host.runtimeRequest),
  );
  final events = host.runtimeEvents.listen((event) {
    if (event.name == aleraRuntimeHostConnectedEvent) {
      unawaited(starter.look());
    }
  });
  ref.onDispose(() {
    starter.dispose();
    unawaited(events.cancel());
  });
  unawaited(Future<void>.value().then((_) => starter.look()));
}
