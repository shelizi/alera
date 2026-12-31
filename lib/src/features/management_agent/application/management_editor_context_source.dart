import 'dart:async';

import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/foundation.dart';
import 'package:path/path.dart' as p;

/// What outlives the source, which is made anew with every rebuild.
class _ChatMemory extends ChangeNotifier {
  /// Tabs left out, or whose secret text is taken along, until the next
  /// message or until another tab is in front.
  String? leftOut;
  String? secretTab;
  ManagementEditorContext? kept;
  bool dropped = false;

  /// The unsaved text each conversation already has, per tab.
  final sent = <String, Map<String, String>>{};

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
    final tab = state().activeWorkspaceTab?.id;
    if (_memory.leftOut != tab) _memory.leftOut = null;
    if (_memory.secretTab != tab) _memory.secretTab = null;
    if (tab == _memory.leftOut) return null;
    return editorContextOfActiveTab(
      state(),
      editors,
      withSecret: _memory.secretTab == tab,
    );
  }

  @override
  bool get droppedLast => _memory.dropped;

  @override
  void dismiss() {
    if (_memory.kept != null) {
      _memory.kept = null;
    } else {
      _memory.leftOut = state().activeWorkspaceTab?.id;
    }
    _memory.changed();
  }

  @override
  void attachSecret() {
    _memory
      ..secretTab = state().activeWorkspaceTab?.id
      ..changed();
  }

  @override
  String compose(
    String words, {
    required String conversation,
    int maxBytes = 65536,
  }) {
    var context = attached;
    final known = _memory.sent[conversation]?[context?.tabId];
    if (context != null &&
        context.contentState == 'full' &&
        context.content == known) {
      context = context.withContent('', 'unchanged');
    }
    final composed = managementWithEditorContext(
      words,
      context,
      maxBytes: maxBytes,
    );
    final went = managementSplitEditorContext(composed).context;
    if (went != null && went.contentState == 'full') {
      (_memory.sent[conversation] ??= {})[went.tabId] = went.content;
    }
    _memory
      ..dropped = context != null && went == null && !words.startsWith('/')
      ..kept = null
      ..leftOut = null
      ..secretTab = null
      ..changed();
    return composed;
  }

  @override
  void forget(String conversation) => _memory.sent.remove(conversation);

  @override
  void keep(ManagementEditorContext context) {
    _memory
      ..kept = context
      ..changed();
  }

  @override
  void open(ManagementEditorContext context) => unawaited(openContext(context));
}

/// Null unless the active tab shows a file of the workspace. A file from
/// outside, which only the user may open, is never told of.
ManagementEditorContext? editorContextOfActiveTab(
  WorkbenchState state,
  EditorSessionRegistry editors, {
  bool withSecret = false,
}) {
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
  final dirty = editors.isDirty(tab.id);
  final shown = !secret || withSecret;
  final text = shown ? editors.snapshotForMcp(tab.id)?.text : null;
  final around = text == null || !selected
      ? (before: '', after: '')
      : _linesAround(text, view.selectionStart!, view.selectionEnd!);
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
    selection: shown ? view?.selection ?? '' : '',
    before: around.before,
    after: around.after,
    content: dirty ? text ?? '' : '',
    contentState: dirty && text != null ? 'full' : '',
    unsaved: dirty,
    secret: secret,
  );
}

({String before, String after}) _linesAround(String text, int start, int end) {
  const lines = 10;
  final all = text.split('\n');
  final first = (start - 1).clamp(0, all.length);
  final last = end.clamp(0, all.length);
  return (
    before: all.sublist((first - lines).clamp(0, first), first).join('\n'),
    after: all.sublist(last, (last + lines).clamp(last, all.length)).join('\n'),
  );
}
