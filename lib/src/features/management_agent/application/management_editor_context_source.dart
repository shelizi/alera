import 'dart:async';

import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:code_forge/code_forge.dart' show CodeForgeController;
import 'package:flutter/foundation.dart';
import 'package:uuid/uuid.dart';
import 'package:path/path.dart' as p;

/// What outlives the source, which is made anew with every rebuild.
class _ChatMemory extends ChangeNotifier {
  /// Tabs left out, or whose secret text is taken along, until the next
  /// message or until another tab is in front.
  String? leftOut;
  String? secretTab;
  bool dropped = false;

  /// A request whose conversation is about to be shown.
  String? wantedConversation;
  String? wantedEdit;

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
    this.attaching = true,
    Future<void> Function(ManagementEditorContext context)? openForReview,
  }) : openForReview = openForReview ?? openContext;

  final WorkbenchState Function() state;
  final EditorSessionRegistry editors;
  final Future<void> Function(ManagementEditorContext context) openContext;
  final Future<void> Function(ManagementEditorContext context) openForReview;

  /// False for a chat that is not beside the editor, which only opens cards
  /// and reviews changes.
  final bool attaching;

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
  ManagementEditorContext? get attached => _attached(withText: false);

  /// [attached] with the text around it, which is only copied for a message.
  ManagementEditorContext? captureContext() => _attached(withText: true);

  ManagementEditorContext? _attached({required bool withText}) {
    if (!attaching) return null;
    final tab = state().activeWorkspaceTab?.id;
    if (_memory.leftOut != tab) _memory.leftOut = null;
    if (_memory.secretTab != tab) _memory.secretTab = null;
    if (tab == _memory.leftOut) return null;
    return editorContextOfActiveTab(
      state(),
      editors,
      withSecret: _memory.secretTab == tab,
      withText: withText,
    );
  }

  @override
  bool get droppedLast => attaching && _memory.dropped;

  @override
  void dismiss() {
    _memory.leftOut = state().activeWorkspaceTab?.id;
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
    required String? conversation,
    int maxBytes = 65536,
  }) => attaching
      ? composeWith(
          words,
          captureContext(),
          capture(),
          conversation: conversation,
          maxBytes: maxBytes,
        )
      : words;

  /// The text a change asked for now would be about.
  EditorEditTarget? capture() {
    final current = state();
    final tab = current.activeWorkspaceTab;
    final workspace = current.activeWorkspace;
    final path = tab?.filePath;
    if (tab == null || workspace == null || path == null) return null;
    final view = editors.editorViewFor(tab.id);
    final text = editors.snapshotForMcp(tab.id)?.text;
    final from = view?.startOffset;
    final to = view?.endOffset;
    if (text == null || from == null || to == null) return null;
    // The editor counts code points, everything from here on UTF-16.
    final start = CodeForgeController.scalarToUtf16Offset(text, from);
    final end = CodeForgeController.scalarToUtf16Offset(text, to);
    return EditorEditTarget(
      tabId: tab.id,
      workspaceId: workspace.id,
      path: path,
      absolutePath: p.join(workspace.path, path),
      start: start,
      end: end,
      text: text,
    );
  }

  /// [compose] with what was taken when a request was made. [conversation] is
  /// null when nothing says that the receiver keeps what it gets.
  String composeWith(
    String words,
    ManagementEditorContext? context,
    EditorEditTarget? target, {
    required String? conversation,
    bool assistant = false,
    String instructions = '',
    bool wholeFile = false,
    int maxBytes = 65536,
  }) {
    // A command such as `/compact` may make the Agent forget.
    if (words.startsWith('/') && conversation != null) forget(conversation);
    if (context != null && target != null && context.tabId == target.tabId) {
      final editId = const Uuid().v4().substring(0, 8);
      editors.editTargets[editId] = target;
      context = context.copy(
        ask: assistant
            ? managementEditorAssistAsk(editId, instructions: instructions)
            : managementEditAsk(editId, instructions: instructions),
      );
    }
    // For an Agent that cannot read the file. The text of a file that looks
    // like a secret only goes when the context already carries it.
    if (wholeFile &&
        context != null &&
        target != null &&
        context.tabId == target.tabId &&
        !context.secret &&
        context.content.isEmpty) {
      context = context.copy(content: target.text, contentState: 'full');
    }
    final known = _memory.sent[conversation]?[context?.tabId];
    if (context != null &&
        context.contentState == 'full' &&
        context.content == known) {
      context = context.copy(content: '', contentState: 'unchanged');
    }
    final composed = managementWithEditorContext(
      words,
      context,
      maxBytes: maxBytes,
    );
    final went = managementSplitEditorContext(composed).context;
    if (conversation != null && went != null && went.contentState == 'full') {
      (_memory.sent[conversation] ??= {})[went.tabId] = went.content;
    }
    _memory
      ..dropped = context != null && went == null && !words.startsWith('/')
      ..leftOut = null
      ..secretTab = null
      ..changed();
    return composed;
  }

  /// Also every generation and recipient under [conversation].
  @override
  void forget(String conversation) => _memory.sent.removeWhere(
    (key, _) => key == conversation || key.startsWith('$conversation:'),
  );

  @override
  bool canReview(String editId) => editors.editTargets.containsKey(editId);

  @override
  Future<void> review(String editId, String proposal) async {
    final target = editors.editTargets[editId];
    if (target == null) return;
    await openForReview(
      ManagementEditorContext(
        tabId: target.tabId,
        path: target.path,
        absolutePath: target.absolutePath,
        workspaceId: target.workspaceId,
      ),
    );
    editors.showProposal(target, ManagementEditProposal(text: proposal));
  }

  /// The chat that shows [conversation] goes to the request of [editId].
  void want(String conversation, String? editId) {
    _memory
      ..wantedConversation = conversation
      ..wantedEdit = editId
      ..changed();
  }

  @override
  String? wanted(String conversation) =>
      _memory.wantedConversation == conversation ? _memory.wantedEdit : null;

  @override
  void shown() => _memory.wantedConversation = _memory.wantedEdit = null;

  @override
  void open(ManagementEditorContext context) => unawaited(openContext(context));
}

/// Null unless the active tab shows a file of the workspace. A file from
/// outside, which only the user may open, is never told of.
ManagementEditorContext? editorContextOfActiveTab(
  WorkbenchState state,
  EditorSessionRegistry editors, {
  bool withSecret = false,
  bool withText = true,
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
  final text = shown && withText ? editors.snapshotForMcp(tab.id)?.text : null;
  final cursor = view?.cursorLine;
  final around = text == null
      ? (before: '', after: '')
      : selected
      ? _linesAround(text, view.selectionStart!, view.selectionEnd!)
      : cursor == null
      ? (before: '', after: '')
      : _linesAround(text, cursor, cursor - 1);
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
    cursorLine: selected ? null : view?.cursorLine,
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
