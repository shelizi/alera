import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'sidebar_prefs.g.dart';

/// Grouping, order and collapsed groups of the sidebar. The Host shares them
/// with the desktop and mobile apps.
@riverpod
class SidebarPrefs extends _$SidebarPrefs {
  Future<void> _saving = Future.value();

  /// Shown at once, until the Host has answered.
  MobileViewPrefs? _wanted;

  @override
  MobileViewPrefs build(String runtimeId) {
    final stored = ref
        .watch(hostCatalogProvider(runtimeId))
        .value
        ?.snapshot
        ?.viewPrefs;
    return _wanted ?? stored ?? const .new();
  }

  /// Applies [change] here and on the Host. The changes run one at a time, each
  /// on top of what the Host has by then.
  Future<void> change(MobileViewPrefs Function(MobileViewPrefs prefs) change) {
    state = _wanted = change(state);
    final shown = _wanted;
    return _saving = _saving.then((_) async {
      try {
        final client = await ref.read(hostConnectionProvider(runtimeId).future);
        // An older Host does not share them, so they only last here.
        if (!client.supportsWorkspaceSidebarParity) return;
        final saved = await client.updateWorkbenchViewPrefs(
          change(await client.loadWorkbenchViewPrefs()),
        );
        if (!ref.mounted || !identical(_wanted, shown)) return;
        state = _wanted = saved;
        // The Host does not announce these, so the catalog must be read again.
        ref.invalidate(hostCatalogProvider(runtimeId));
        await ref.read(hostCatalogProvider(runtimeId).future);
        if (ref.mounted && identical(_wanted, saved)) _wanted = null;
      } on Object {
        if (!ref.mounted) return;
        _wanted = null;
        ref.invalidateSelf();
      }
    });
  }
}

/// [ids] without [id], or with it when it was missing.
Set<String> toggled(Set<String> ids, String id) =>
    ids.contains(id) ? ({...ids}..remove(id)) : {...ids, id};
