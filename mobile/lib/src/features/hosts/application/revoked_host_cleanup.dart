import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_coordinator.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_management_memories.dart';
import 'package:alera_mobile/src/features/terminal/application/workspace_tab_visit_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_visit_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

/// Takes off the screen and the phone what came from a Host this device may no
/// longer see. Unsent text and waiting messages go too, as in the browser
/// client, unless the caller cannot tell that the access is really gone.
class RevokedHostCleanup({
  required final String? Function() openHostId,
  required final void Function() returnToHostList,
  required final void Function(String hostId) forgetChats,
  required final void Function(String hostId) forgetCaches,
  required final Future<void> Function(String hostId) forgetLocation,
}) {
  factory of(Ref ref) => RevokedHostCleanup(
    openHostId: () =>
        ref.read(lastOpenedLocationCoordinatorProvider).current?.hostId,
    returnToHostList: () =>
        aleraNavigatorKey.currentState?.popUntil((route) => route.isFirst),
    forgetChats: (hostId) =>
        ref.read(mobileManagementMemoriesProvider).forget(hostId),
    forgetCaches: (hostId) {
      ref.read(workspaceTabVisitCacheProvider).forgetHost(hostId);
      ref.read(mobileListVisitCacheProvider).forgetHost(hostId);
      ref.read(mobileWorkspaceBrowseCacheProvider).forgetHost(hostId);
      ref.read(mobileGitReadCacheProvider).forgetHost(hostId);
    },
    forgetLocation: (hostId) =>
        ref.read(lastOpenedLocationCoordinatorProvider).clearIfHost(hostId),
  );

  Future<void> run(String hostId, {bool keepUnsent = false}) async {
    // Screens of another Host stay where they are.
    if (openHostId() == hostId) returnToHostList();
    if (!keepUnsent) forgetChats(hostId);
    forgetCaches(hostId);
    await forgetLocation(hostId);
  }
}
