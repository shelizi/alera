import 'package:alera_management/alera_management.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

MobileRuntimeClient? usableMobileManagementClient(
  AsyncValue<MobileRuntimeClient> state,
) {
  final client = state.value;
  return !state.isLoading &&
          !state.hasError &&
          client != null &&
          client.isConnectionUsable
      ? client
      : null;
}

/// Null unless it is the connection of exactly [identity].
MobileRuntimeClient? mobileManagementConnection(
  WidgetRef ref,
  String hostId,
  MobileManagementHostIdentity identity,
) {
  final hosts = ref.read(pairedHostsControllerProvider);
  final host = hosts.value?.where((host) => host.id == hostId).firstOrNull;
  if (hosts.hasError ||
      host == null ||
      mobileManagementIdentity(host) != identity) {
    return null;
  }
  return usableMobileManagementClient(
    ref.read(hostConnectionControllerProvider(hostId)),
  );
}

/// What waits in the conversations, refused when [current] is no longer
/// [client] before or after the Host answered.
Future<ManagementJson> mobileManagementAttention(
  MobileRuntimeClient? client,
  MobileRuntimeClient? Function() current,
) async {
  MobileRuntimeClient same() {
    final now = current();
    if (now == null || !identical(now, client)) {
      throw StateError('Management Host changed');
    }
    return now;
  }

  final result = await same().request(
    'mobile.management.attention',
    const {},
    const Duration(seconds: 10),
  );
  same();
  return managementJson(result);
}
