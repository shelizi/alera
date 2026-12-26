import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workbench_panes.g.dart';

/// The splits of one workspace, kept until the page is reloaded.
@Riverpod(keepAlive: true)
class WorkbenchPanes extends _$WorkbenchPanes {
  @override
  PaneLayout build(String runtimeId, String workspaceId) => const .new();

  WorkbenchItem? get _current =>
      WorkbenchItem.of(ref.read(workbenchPlaceControllerProvider));

  void put(
    WorkbenchItem item, {
    int? pane,
    PaneSide? side,
    WorkbenchItem? spare,
  }) {
    final next = state.put(
      item,
      pane ?? state.focused,
      side: side,
      current: _current,
      spare: spare,
    );
    if (identical(next, state)) return;
    state = next;
    _show(item);
  }

  void focus(int pane) {
    if (pane == state.focused) return;
    final leaf = state.leaves.where((leaf) => leaf.id == pane).firstOrNull;
    if (leaf == null) return;
    final item = leaf.item;
    state = state.focus(pane, current: _current);
    _show(item);
  }

  /// Focuses the pane that already shows [item], or else shows it in the
  /// focused one.
  void open(WorkbenchItem item) {
    final shown = state.showing(item);
    shown == null ? _show(item) : focus(shown.id);
  }

  void close([int? pane]) {
    if (!state.isSplit) return;
    final closed = pane ?? state.focused;
    final wasFocused = closed == state.focused;
    state = state.close(closed, current: _current);
    if (!wasFocused) return;
    _show(state.leaves.firstWhere((leaf) => leaf.id == state.focused).item);
  }

  void resize(int split, double fraction) =>
      state = state.resize(split, fraction);

  void _show(WorkbenchItem? item) {
    final place = ref.read(workbenchPlaceControllerProvider.notifier);
    switch (item) {
      case WorkbenchItem(:final tabId?):
        place.openTerminal(workspaceId, tabId);
      case WorkbenchItem(:final document?):
        place.openDocument(workspaceId, document);
      case _:
    }
  }
}
