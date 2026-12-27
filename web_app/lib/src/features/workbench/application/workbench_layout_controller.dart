import 'dart:convert';

import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/domain/diff_options.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workbench_layout_controller.g.dart';

/// `main` supplies the browser store, which only compiles for the web.
@Riverpod(keepAlive: true)
WorkbenchLayoutStore workbenchLayoutStore(Ref ref) =>
    throw UnimplementedError('Override workbenchLayoutStoreProvider.');

@Riverpod(keepAlive: true)
class WorkbenchLayoutController extends _$WorkbenchLayoutController {
  @override
  WorkbenchLayout build() {
    final saved = ref.watch(workbenchLayoutStoreProvider).read();
    if (saved == null) return const .new();
    try {
      return .fromJson(jsonDecode(saved) as Map<String, Object?>);
    } on Object {
      return const .new();
    }
  }

  void toggleSidebar() =>
      _set(state.copyWith(sidebarCollapsed: !state.sidebarCollapsed));

  void togglePanel() =>
      _set(state.copyWith(panelCollapsed: !state.panelCollapsed));

  void showPanel(WorkbenchPanel panel) =>
      _set(state.copyWith(panel: panel, panelCollapsed: false));

  /// Called for every pixel of a drag, so it is only saved by [saveWidths].
  void resizeSidebar(double width) =>
      state = state.copyWith(sidebarWidth: width);

  void resizePanel(double width) => state = state.copyWith(panelWidth: width);

  void orderTabs(String workspaceId, List<String> keys) =>
      _set(state.withTabOrder(workspaceId, keys));

  void showAgentsAsList(bool asList) =>
      _set(state.copyWith(agentsAsList: asList));

  void expandAgents(Set<String> workspaceIds) =>
      _set(state.copyWith(expandedAgents: workspaceIds));

  void toggleBots() =>
      _set(state.copyWith(botsCollapsed: !state.botsCollapsed));

  void pinQuota(String key, {required bool pinned}) => _set(
    state.copyWith(
      unpinnedQuotas: pinned
          ? state.unpinnedQuotas.difference({key})
          : {...state.unpinnedQuotas, key},
    ),
  );

  void listChanges({bool? asTree, bool? byArea}) =>
      _set(state.copyWith(changesAsTree: asTree, changesByArea: byArea));

  void showDiffs(DiffOptions options) => _set(state.copyWith(diff: options));

  void showCommits({required bool open}) =>
      _set(state.copyWith(commitsOpen: open));

  void resizeCommits(double height) => state = state.copyWith(
    commitsHeight: height.clamp(
      AleraWebTokens.commitsMinHeight,
      AleraWebTokens.commitsMaxHeight,
    ),
  );

  void saveWidths() => _set(state);

  void _set(WorkbenchLayout layout) {
    state = layout;
    ref.read(workbenchLayoutStoreProvider).write(jsonEncode(layout.toJson()));
  }
}

/// The page in the middle. Every visit starts with the terminals, but a reload
/// stays where it was.
@Riverpod(keepAlive: true)
class CurrentWorkbenchView extends _$CurrentWorkbenchView {
  @override
  WorkbenchView build() {
    final store = ref.watch(pageStateStoreProvider);
    listenSelf((_, view) => store.write(_key, view.name));
    return store.restore(
          _key,
          (name) => WorkbenchView.values.byName(name as String),
        ) ??
        .workspace;
  }

  static const _key = 'view';

  void show(WorkbenchView view) => state = view;
}
