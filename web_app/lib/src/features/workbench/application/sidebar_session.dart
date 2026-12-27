import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/domain/workspace_visits.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'sidebar_session.g.dart';

typedef SidebarSessionState = ({String query, Set<String> expandedBuckets});

/// What the sidebar keeps until the tab is closed: the search, and which of the
/// Not Active and Archived groups were opened.
@Riverpod(keepAlive: true)
class SidebarSession extends _$SidebarSession {
  @override
  SidebarSessionState build(String runtimeId) {
    final store = ref.watch(pageStateStoreProvider);
    final (query, buckets) = (
      'sidebar/$runtimeId/query',
      'sidebar/$runtimeId/buckets',
    );
    listenSelf((_, session) {
      store
        ..write(query, session.query)
        ..write(buckets, [...session.expandedBuckets]);
    });
    return (
      query: store.restore(query, (text) => text as String) ?? '',
      expandedBuckets: store.strings(buckets),
    );
  }

  void search(String query) =>
      state = (query: query, expandedBuckets: state.expandedBuckets);

  void toggleBucket(String key) {
    final expanded = {...state.expandedBuckets};
    if (!expanded.remove(key)) expanded.add(key);
    state = (query: state.query, expandedBuckets: expanded);
  }
}

/// The workspaces of one Host in the order they were opened, however that was.
@Riverpod(keepAlive: true)
class WorkspaceNavigation extends _$WorkspaceNavigation {
  @override
  WorkspaceVisits build(String runtimeId) {
    String? opened(WorkbenchPlace? place) =>
        place?.runtimeId == runtimeId ? place?.workspaceId : null;
    ref.listen(workbenchPlaceControllerProvider, (_, place) {
      if (opened(place) case final id?) state = state.visit(id);
    });
    final id = opened(ref.read(workbenchPlaceControllerProvider));
    return id == null ? const .new() : const WorkspaceVisits().visit(id);
  }

  /// Makes [visits] the current ones, and returns the workspace to open.
  String goTo(WorkspaceVisits visits) {
    state = visits;
    return visits.current!;
  }
}
