import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workbench_panes.g.dart';

/// The splits of one workspace and the tabs in them. A reload brings
/// them back.
@Riverpod(keepAlive: true)
class WorkbenchPanes extends _$WorkbenchPanes {
  @override
  PaneLayout build(String runtimeId, String workspaceId) {
    // A file opened from a side panel goes to the focused pane.
    ref.listen(workbenchPlaceControllerProvider, (_, place) {
      final item = _itemOf(place);
      if (item == null || item == state.shownIn(state.focused)) return;
      state = state.show(item, state.homes[item] ?? state.focused);
    });
    final store = ref.watch(pageStateStoreProvider);
    final key = 'panes/$runtimeId/$workspaceId';
    listenSelf((_, layout) => store.write(key, layout.toJson()));
    final item = _itemOf(ref.read(workbenchPlaceControllerProvider));
    final saved = store.restore(key, PaneLayout.fromJson);
    if (saved == null) return .new(root: PaneLeaf(0, item));
    return item == null || item == saved.shownIn(saved.focused)
        ? saved
        : saved.show(item, saved.paneOf(item));
  }

  WorkbenchItem? _itemOf(WorkbenchPlace? place) =>
      place?.runtimeId == runtimeId && place?.workspaceId == workspaceId
      ? .of(place)
      : null;

  /// Moves [item] to [pane], or to a new one at a [side] of it. [items] are all
  /// tabs there are.
  void put(
    WorkbenchItem item, {
    required Iterable<WorkbenchItem> items,
    int? pane,
    PaneSide? side,
  }) {
    final next = state.put(
      item,
      pane ?? state.focused,
      side: side,
      items: items,
    );
    if (!identical(next, state)) _go(next);
  }

  /// Shows [item] in the pane it belongs to.
  void open(WorkbenchItem item) => _go(state.show(item, state.paneOf(item)));

  void focus(int pane) {
    if (pane != state.focused) _go(state.focus(pane));
  }

  void close([int? pane]) => _go(state.close(pane ?? state.focused));

  void tidy(Iterable<WorkbenchItem> items) => _go(state.tidy(items));

  void resize(int split, double fraction) =>
      state = state.resize(split, fraction);

  void _go(PaneLayout layout) {
    state = layout;
    final place = ref.read(workbenchPlaceControllerProvider.notifier);
    final documents = ref.read(workbenchPlaceControllerProvider)?.documents;
    switch (layout.shownIn(layout.focused)) {
      case WorkbenchItem(:final tabId?):
        place.openTerminal(workspaceId, tabId);
      // One that was closed since must not open again.
      case WorkbenchItem(:final document?)
          when documents?.contains(document) ?? false:
        place.openDocument(workspaceId, document);
      case _:
    }
  }
}
