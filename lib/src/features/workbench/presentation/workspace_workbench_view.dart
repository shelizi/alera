import 'dart:async';

import 'package:alera/src/design_system/feedback/alera_scrollable_tooltip.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:alera/src/features/workbench/application/global_agent_dashboard_navigation.dart';
import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/providers.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera/src/features/ai_assist/application/agent_title_providers.dart';
import 'package:alera/src/features/ai_assist/application/agent_title_service.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';

import 'dart:math' as math;

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_horizontal_scroll_view.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:alera/src/features/agent_profiles/application/local_agent_providers.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/agent_status/presentation/agent_identity_icon.dart';
import 'package:alera/src/features/workbench/presentation/widgets/agent_session_presentation.dart';
import 'package:alera/src/design_system/feedback/alera_status_dot.dart';
import 'package:alera/src/features/management_agent/application/management_open_agents.dart';
import 'package:alera/src/features/management_agent/presentation/management_agent_link.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/workbench_tab_acknowledgements.dart';
import 'package:alera/src/features/workbench/application/detached_tab_window_service.dart';
import 'package:alera/src/features/workbench/application/detached_tab_drag_preview.dart';
import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/foundation.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_file_source.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/application/external_editor_file_watchers.dart';
import 'package:alera/src/features/workbench/application/workspace_file_preview_kind.dart';
import 'package:alera/src/features/workbench/application/workspace_editor_file_watcher.dart';
import 'package:alera/src/features/workbench/presentation/file_drop_hit_test.dart';
import 'package:alera/src/features/workbench/presentation/mobile_driver_overlay.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera/src/features/workbench/presentation/terminal_runtime.dart';
import 'package:alera/src/features/workbench/presentation/terminal_surface.dart';
import 'package:alera/src/features/workbench/presentation/terminal_execution_origin_badge.dart';
import 'package:alera/src/features/workbench/presentation/web_preview_launchers.dart';
import 'package:alera/src/features/workbench/presentation/workbench_cover_scope.dart';
import 'package:alera/src/features/workbench/presentation/workbench_tab_drag_data.dart';
import 'package:alera/src/features/workbench/presentation/workbench_dialog_launchers.dart';
import 'package:alera/src/features/workbench/presentation/workbench_editor_reload.dart';
import 'package:alera/src/features/workbench/presentation/workbench_tab_attention_presentation.dart';
import 'package:alera/src/features/workbench/presentation/workspace_markdown_viewer_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_editor_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_branch_compare_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_file_compare.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_history_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_image_preview_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_merman_viewer_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_pdf_viewer_surface.dart';
import 'package:alera/src/features/workbench/presentation/workspace_web_preview_surface.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

part 'workspace_workbench_layout_view.dart';
part 'workspace_workbench_pane.dart';
part 'workspace_workbench_file_drop.dart';
part 'workspace_workbench_tab_content.dart';
part 'workspace_workbench_tab_strip.dart';
part 'workspace_workbench_new_tab_button.dart';
part 'workspace_workbench_tab_strip_drop.dart';
part 'workspace_workbench_tab_chips.dart';
part 'workspace_workbench_tab_menu.dart';
part 'workspace_workbench_resize_handle.dart';

typedef CreateTerminalTabCallback = Future<void> Function({
  String? targetGroupId,
});
typedef CreateUntitledTabCallback = Future<void> Function({
  String? targetGroupId,
});

/// Files of the computer were dropped on the tabs or the editor of a pane.
typedef OpenDroppedFilesCallback = void Function(
  List<String> paths, {
  required String targetGroupId,
});

typedef CreateAgentTabCallback = Future<void> Function({
  required AgentType agentType,
  String? targetGroupId,
});
typedef OpenFileTabCallback = Future<void> Function({
  required String relativePath,
  String? targetGroupId,
});
typedef OpenMarkdownFileTabCallback = Future<void> Function({
  required String relativePath,
  String? targetGroupId,
  String? fragment,
});
typedef SelectWorkspaceTabCallback = void Function({
  required String groupId,
  required String tabId,
});
typedef MoveWorkspaceTabCallback = Future<void> Function({
  required String tabId,
  required String targetGroupId,
  required WorkbenchDropZone zone,
  int? index,
});
typedef SplitWorkbenchGroupCallback = Future<void> Function({
  required String groupId,
  required WorkbenchDropZone zone,
});
typedef MergeWorkbenchGroupCallback = Future<void> Function({
  required String groupId,
});
typedef ActivateWorkbenchGroupCallback = void Function({
  required String groupId,
});
typedef UpdateWorkbenchSplitRatioCallback = void Function({
  required List<int> nodePath,
  required double ratio,
});
typedef RenameWorkspaceTabCallback = Future<void> Function({
  required String tabId,
  required String title,
});
typedef OpenWorkspaceFileCallback = Future<void> Function(String relativePath);

enum WorkbenchBesideFileKind { editor, markdown, merman }

typedef OpenWorkbenchFileBesideCallback = Future<void> Function({
  required String relativePath,
  required String originTabId,
  required WorkbenchBesideFileKind kind,
  String? fragment,
});
typedef OpenExternalTerminalCallback = Future<void> Function(
  WorkspaceTabRecord tab,
);

/// Renders the real editor/terminal/diff surface in a detached Windows
/// engine. The workspace/tab database records continue to belong to the main
/// window; the child only owns its view, not the lifecycle of the tab.
class const DetachedWorkspaceTabSurface({
  super.key,
  required final Workspace workspace,
  required final WorkspaceTabRecord tab,
  required final TerminalRuntime terminalRuntime,
  required final ValueChanged<String> onOpenFile,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _WorkspaceTabContent(
    workspace: workspace,
    sourceControlScope: null,
    tab: tab,
    autofocus: true,
    terminalRuntime: terminalRuntime,
    mobileDriverPresence: null,
    onOpenEditorTab: onOpenFile,
    onOpenMarkdownViewerTab: (relativePath, fragment) =>
        onOpenFile(relativePath),
    onOpenMermanPreview: onOpenFile,
  );
}

@visibleForTesting
String workspaceTabTitleForTesting(WorkspaceTabRecord tab) =>
    _workspaceTabTitle(tab);

String _workspaceTabTitle(WorkspaceTabRecord tab) => tab.title;

/// The stored name of the Commit Graph is English, so it is translated where
/// it shows. A name the user gave stays.
String _shownTabTitle(BuildContext context, WorkspaceTabRecord tab) =>
    tab.kind == WorkspaceTabKind.gitHistory &&
        !tab.hasManualTitle &&
        tab.title == 'Commit Graph'
    ? context.tr(tab.title)
    : _workspaceTabTitle(tab);

@visibleForTesting
int splitRatioFlexForTesting(double ratio) =>
    (ratio * 1000).round().clamp(1, 1000).toInt();

@visibleForTesting
Rect splitDirectionFillRectForTesting(WorkbenchDropZone zone, Size size) {
  return switch (zone) {
    WorkbenchDropZone.right => Rect.fromLTWH(
      size.width * 0.6,
      0,
      size.width * 0.4,
      size.height,
    ),
    WorkbenchDropZone.left => Rect.fromLTWH(
      0,
      0,
      size.width * 0.4,
      size.height,
    ),
    WorkbenchDropZone.down => Rect.fromLTWH(
      0,
      size.height * 0.6,
      size.width,
      size.height * 0.4,
    ),
    WorkbenchDropZone.up => Rect.fromLTWH(0, 0, size.width, size.height * 0.4),
    WorkbenchDropZone.center => Rect.zero,
  };
}

@visibleForTesting
bool splitDirectionShouldRepaintForTesting(
  WorkbenchDropZone previousZone,
  WorkbenchDropZone nextZone,
) => previousZone != nextZone;

@visibleForTesting
Widget buildFallbackSplitViewForTesting({
  required WorkbenchSplitAxis axis,
  required double ratio,
  required Widget first,
  required Widget second,
}) {
  return Flex(
    direction: axis == WorkbenchSplitAxis.horizontal
        ? Axis.horizontal
        : Axis.vertical,
    children: <Widget>[
      Expanded(flex: splitRatioFlexForTesting(ratio), child: first),
      _SplitResizeHandle(axis: axis, onRatioDelta: (_) {}),
      Expanded(flex: splitRatioFlexForTesting(1 - ratio), child: second),
    ],
  );
}

@visibleForTesting
Widget buildSplitViewForAvailableSizeForTesting({
  required double available,
  required WorkbenchSplitAxis axis,
  required double ratio,
  required Widget first,
  required Widget second,
  required Widget Function() buildRegularView,
}) {
  if (!available.isFinite || available <= AleraTokens.space16) {
    return buildFallbackSplitViewForTesting(
      axis: axis,
      ratio: ratio,
      first: first,
      second: second,
    );
  }
  return buildRegularView();
}

@visibleForTesting
bool splitDirectionPainterShouldRepaintForTesting(
  WorkbenchDropZone previousZone,
  WorkbenchDropZone nextZone,
) {
  return _SplitDirectionPainter(zone: nextZone)
      .shouldRepaint(_SplitDirectionPainter(zone: previousZone));
}

class const WorkspaceWorkbenchView({
  super.key,
  required final Project project,
  required final Workspace workspace,
  final WorkspaceSourceControlScope? sourceControlScope,
  required final List<WorkspaceTabRecord> tabs,
  required final WorkbenchLayout? layout,
  required final TerminalRuntime terminalRuntime,
  final WorkbenchMobileDriverPresence? mobileDriverPresence,
  // Explicit snapshots are supported for embedded/test views. The main
  // shell omits this so each tab observes its own live attention.
  final Map<String, AgentStatusEntry>? agentStatuses,
  required final CreateTerminalTabCallback onCreateTab,
  final CreateUntitledTabCallback? onCreateUntitledTab,
  final OpenDroppedFilesCallback? onOpenDroppedFiles,
  required final CreateAgentTabCallback onCreateAgentTab,
  required final OpenFileTabCallback onOpenEditorTab,
  required final OpenMarkdownFileTabCallback onOpenMarkdownViewerTab,
  required final SelectWorkspaceTabCallback onSelectTab,
  required final ValueChanged<String> onCloseTab,
  required final ValueChanged<List<String>> onCloseTabs,
  required final RenameWorkspaceTabCallback onRenameTab,
  final OpenExternalTerminalCallback? onOpenExternalTerminal,
  required final OpenWorkspaceFileCallback onOpenEditor,
  required final OpenWorkspaceFileCallback onOpenMermanPreview,
  final OpenWorkbenchFileBesideCallback? onOpenFileBeside,
  required final MoveWorkspaceTabCallback onMoveTab,
  required final SplitWorkbenchGroupCallback onSplitGroup,
  required final MergeWorkbenchGroupCallback onMergeGroup,
  required final ActivateWorkbenchGroupCallback onActivateGroup,
  required final UpdateWorkbenchSplitRatioCallback onUpdateSplitRatio,
  final ValueChanged<String>? onKeepPreviewTab,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceWorkbenchView> createState() =>
      _WorkspaceWorkbenchViewState();
}

class _WorkspaceWorkbenchViewState
    extends ConsumerState<WorkspaceWorkbenchView> {
  final _tabDragController = _WorkbenchTabDragController();
  late final WorkspaceEditorFileWatcher _editorFileWatcher;
  late final ExternalEditorFileWatchers _externalFileWatchers;

  @override
  void initState() {
    super.initState();
    final workspaceFiles = ref.read(workspaceFileServiceProvider);
    final editorSessions = ref.read(editorSessionRegistryProvider);
    WorkspaceEditorFileWatcher createWatcher() => WorkspaceEditorFileWatcher(
      workspaceFiles: workspaceFiles,
      editorSessions: editorSessions,
    );
    _editorFileWatcher = createWatcher();
    _externalFileWatchers = ExternalEditorFileWatchers(createWatcher);
    unawaited(_syncEditorFileWatcher());
  }

  @override
  void didUpdateWidget(covariant WorkspaceWorkbenchView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.workspace.path != widget.workspace.path ||
        !identical(oldWidget.tabs, widget.tabs)) {
      unawaited(_syncEditorFileWatcher());
    }
  }

  @override
  void dispose() {
    unawaited(_editorFileWatcher.dispose());
    unawaited(_externalFileWatchers.dispose());
    _tabDragController.dispose();
    super.dispose();
  }

  Future<void> _syncEditorFileWatcher() {
    unawaited(
      _externalFileWatchers.update(<String>[
        for (final tab in widget.tabs)
          if (tab.kind == WorkspaceTabKind.editor) ?tab.externalFilePath,
      ]),
    );
    return _editorFileWatcher.update(
      workspacePath: widget.workspace.path,
      openRelativePaths: widget.tabs
          .where(
            (tab) =>
                tab.kind == WorkspaceTabKind.editor ||
                tab.kind == WorkspaceTabKind.markdownViewer,
          )
          .map((tab) => tab.filePath)
          .whereType<String>(),
    );
  }

  @override
  Widget build(BuildContext context) {
    final resolvedLayout =
        widget.layout ??
        WorkbenchLayout.single(
          workspaceId: widget.workspace.id,
          tabIds: <String>[for (final tab in widget.tabs) tab.id],
        );
    return ListenableBuilder(
      listenable: detachedTabWindows,
      builder: (context, _) => _WorkbenchTabDragScope(
        notifier: _tabDragController,
        child: _KeepPreviewTabScope(
          onKeep: widget.onKeepPreviewTab,
          child: _DroppedFilesScope(
            onOpen: widget.onOpenDroppedFiles,
            child: _WorkbenchLayoutView(
              workspace: widget.workspace,
              sourceControlScope: widget.sourceControlScope,
              tabs: widget.tabs
                  .where((tab) => !detachedTabWindows.isDetached(tab.id))
                  .toList(),
              layout: resolvedLayout,
              node: resolvedLayout.root,
              nodePath: const <int>[],
              terminalRuntime: widget.terminalRuntime,
              mobileDriverPresence: widget.mobileDriverPresence,
              agentStatuses: widget.agentStatuses,
              onCreateTab: widget.onCreateTab,
              onCreateUntitledTab: widget.onCreateUntitledTab,
              onCreateAgentTab: widget.onCreateAgentTab,
              onOpenEditorTab: widget.onOpenEditorTab,
              onOpenMarkdownViewerTab: widget.onOpenMarkdownViewerTab,
              onSelectTab: widget.onSelectTab,
              onCloseTab: widget.onCloseTab,
              onCloseTabs: widget.onCloseTabs,
              onRenameTab: widget.onRenameTab,
              onOpenExternalTerminal: widget.onOpenExternalTerminal,
              onOpenEditor: widget.onOpenEditor,
              onOpenMermanPreview: widget.onOpenMermanPreview,
              onOpenFileBeside: widget.onOpenFileBeside,
              onMoveTab: widget.onMoveTab,
              onSplitGroup: widget.onSplitGroup,
              onMergeGroup: widget.onMergeGroup,
              onActivateGroup: widget.onActivateGroup,
              onUpdateSplitRatio: widget.onUpdateSplitRatio,
            ),
          ),
        ),
      ),
    );
  }
}

class _WorkbenchTabDragController() extends ValueNotifier<bool> {
  this : super(false);

  var _generation = 0;
  var _disposed = false;

  void begin() {
    if (_disposed) {
      return;
    }
    _generation += 1;
    value = true;
  }

  void finishAfterLayout() {
    if (_disposed) {
      return;
    }
    final generation = ++_generation;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_disposed && generation == _generation) {
        value = false;
      }
    });
  }

  @override
  void dispose() {
    _disposed = true;
    _generation += 1;
    super.dispose();
  }
}

class const _WorkbenchTabDragScope({
  required super.notifier,
  required super.child,
}) extends InheritedNotifier<_WorkbenchTabDragController> {
  static _WorkbenchTabDragController controllerOf(BuildContext context) {
    final element = context
        .getElementForInheritedWidgetOfExactType<_WorkbenchTabDragScope>();
    final scope = element?.widget as _WorkbenchTabDragScope?;
    return scope!.notifier!;
  }
}

class const _KeepPreviewTabScope({
  required final ValueChanged<String>? onKeep,
  required super.child,
}) extends InheritedWidget {
  static ValueChanged<String>? maybeOf(BuildContext context) {
    return context
        .dependOnInheritedWidgetOfExactType<_KeepPreviewTabScope>()
        ?.onKeep;
  }

  @override
  bool updateShouldNotify(_KeepPreviewTabScope oldWidget) =>
      onKeep != oldWidget.onKeep;
}
