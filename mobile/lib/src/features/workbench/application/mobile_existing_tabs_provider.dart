import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_existing_tabs_provider.g.dart';

/// The catalog is a deliberately on-demand snapshot, not a background
/// history index. Typing into the search field never makes new Host requests.
@riverpod
Future<MobileExistingTabsCatalog> mobileExistingTabs(
  Ref ref,
  String hostId,
) async {
  var cancelled = false;
  ref.onDispose(() => cancelled = true);
  final workspaceClient = await ref.watch(
    workspaceClientProvider(hostId).future,
  );
  if (!ref.mounted || cancelled) throw StateError('Catalog cancelled.');
  final terminalClient = await ref.watch(terminalClientProvider(hostId).future);
  if (!ref.mounted || cancelled) throw StateError('Catalog cancelled.');
  final snapshot = await workspaceClient.workspaceSidebarSnapshot();
  return loadMobileExistingTabs(
    snapshot: snapshot,
    listTabs: terminalClient.listTabs,
    isCancelled: () => cancelled || !ref.mounted,
  );
}
