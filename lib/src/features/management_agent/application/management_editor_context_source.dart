import 'dart:async';

import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/foundation.dart';
import 'package:path/path.dart' as p;

/// What outlives the source, which is made anew with every rebuild.
class _ChatMemory extends ChangeNotifier {
  String? leftOut;
  ManagementEditorContext? kept;

  void changed() => notifyListeners();
}

final _memories = Expando<_ChatMemory>();

/// The editor tab in front, as the chat at the lower right sees it.
class DesktopEditorContextSource implements ManagementEditorContextSource {
  DesktopEditorContextSource({
    required this.state,
    required this.editors,
    required this.openContext,
  });

  final WorkbenchState Function() state;
  final EditorSessionRegistry editors;
  final Future<void> Function(ManagementEditorContext context) openContext;

  _ChatMemory get _memory => _memories[editors] ??= _ChatMemory();
  late final Listenable _changes = Listenable.merge([
    _memory,
    editors.viewRevision,
  ]);

  @override
  void addListener(VoidCallback listener) => _changes.addListener(listener);

  @override
  void removeListener(VoidCallback listener) =>
      _changes.removeListener(listener);

  @override
  ManagementEditorContext? get attached {
    if (_memory.kept case final kept?) return kept;
    final current = editorContextOfActiveTab(state(), editors);
    return current == null || _key(current) == _memory.leftOut ? null : current;
  }

  static String _key(ManagementEditorContext context) =>
      '${context.tabId}:${context.selectionStart}:${context.selectionEnd}';

  @override
  void dismiss() {
    if (_memory.kept != null) {
      _memory.kept = null;
    } else if (attached case final current?) {
      _memory.leftOut = _key(current);
    }
    _memory.changed();
  }

  @override
  void sent() {
    _memory
      ..kept = null
      ..leftOut = null
      ..changed();
  }

  @override
  void keep(ManagementEditorContext context) {
    _memory
      ..kept = context
      ..changed();
  }

  @override
  void open(ManagementEditorContext context) =>
      unawaited(openContext(context));
}

/// Null unless the active tab shows a file of the workspace. A file from
/// outside, which only the user may open, is never told of.
ManagementEditorContext? editorContextOfActiveTab(
  WorkbenchState state,
  EditorSessionRegistry editors,
) {
  final workspace = state.activeWorkspace;
  final tab = state.activeWorkspaceTab;
  if (workspace == null ||
      tab == null ||
      tab.kind != WorkspaceTabKind.editor ||
      tab.externalFilePath != null) {
    return null;
  }
  final path = tab.filePath;
  if (path == null) return null;
  final project = state.projects
      .where((project) => project.id == workspace.projectId)
      .firstOrNull;
  final view = editors.editorViewFor(tab.id);
  final secret = managementIsSecretPath(path);
  final selected = view != null && view.selectionStart != null;
  return ManagementEditorContext(
    tabId: tab.id,
    path: path,
    absolutePath: p.join(workspace.path, path),
    projectId: workspace.projectId,
    projectName: project?.name ?? '',
    workspaceId: workspace.id,
    workspaceName: workspace.name,
    visibleStart: view?.visibleStart,
    visibleEnd: view?.visibleEnd,
    selectionStart: selected ? view.selectionStart : null,
    selectionEnd: selected ? view.selectionEnd : null,
    selection: secret ? '' : view?.selection ?? '',
    unsaved: editors.isDirty(tab.id),
    secret: secret && selected,
  );
}
