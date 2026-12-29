import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

export 'mcp_unmounted_markdown.dart' show readUnmountedMarkdownSnapshot;
export 'mcp_unmounted_editor.dart' show mcpEditorSource, readUnmountedEditorSnapshot;
export 'mcp_unmounted_pdf.dart' show inspectUnmountedPdf;
export 'mcp_unmounted_git.dart' show mcpGitTabIdentity, readUnmountedGitSnapshot, searchUnmountedGitHistoryBatch, searchUnmountedGitDiffBatch;

typedef McpPreviewSnapshot = ({String text, bool dirty});
typedef McpPreviewInspection = ({Map<String, Object?> result, bool Function() isCurrent});
typedef _PreviewKey = (String, String, WorkspaceTabKind);

final class _PreviewOwner {
  _PreviewOwner(
    this.workspacePath,
    this.filePath,
    this.historyScope,
    this.read,
    this.prepare,
    this.searchPdf,
  );
  final String workspacePath;
  final String? filePath;
  final (String?, String?)? historyScope;
  final McpPreviewSnapshot? Function() read;
  final Future<void> Function()? prepare;
  final Future<McpPreviewInspection?> Function(Map arguments)? searchPdf;
}

/// The UI owns loaded preview text. An unmounted fallback is allowed only
/// when no surface is registered, not when a mounted owner is unavailable.
final mcpPreviewRegistryProvider = Provider<McpPreviewRegistry>((ref) {
  final registry = McpPreviewRegistry();
  ref.onDispose(registry.clear);
  return registry;
});

final class McpPreviewRegistry {
  final _owners = <_PreviewKey, Map<Object, _PreviewOwner>>{};

  void register(
    Workspace workspace,
    WorkspaceTabRecord tab,
    Object owner,
    McpPreviewSnapshot? Function() read, {
    Future<void> Function()? prepare,
    Future<McpPreviewInspection?> Function(Map arguments)? searchPdf,
  }) {
    if (workspace.id != tab.workspaceId || tab.isPrivateFile) return;
    final key = (workspace.id, tab.id, tab.kind);
    (_owners[key] ??= {})[owner] = _PreviewOwner(
      workspace.path,
      tab.filePath,
      _historyScope(tab),
      read,
      prepare,
      searchPdf,
    );
  }

  void unregister(Workspace workspace, WorkspaceTabRecord tab, Object owner) {
    final key = (workspace.id, tab.id, tab.kind);
    final owners = _owners[key];
    owners?.remove(owner);
    if (owners?.isEmpty == true) _owners.remove(key);
  }

  (String?, String?)? _historyScope(WorkspaceTabRecord tab) =>
      tab.kind == WorkspaceTabKind.gitHistory
      ? (tab.gitDiffRoot, tab.gitHistoryFilePath)
      : null;

  _PreviewOwner? _findOwner(Workspace workspace, WorkspaceTabRecord tab) {
    if (workspace.id != tab.workspaceId ||
        !workspace.isActive ||
        workspace.isArchived) {
      return null;
    }
    final owners = _owners[(workspace.id, tab.id, tab.kind)];
    if (owners == null || owners.length != 1) return null;
    final owner = owners.values.single;
    if (owner.workspacePath != workspace.path ||
        owner.filePath != tab.filePath ||
        owner.historyScope != _historyScope(tab)) {
      return null;
    }
    return owner;
  }

  McpPreviewSnapshot? snapshot(Workspace workspace, WorkspaceTabRecord tab) =>
      _findOwner(workspace, tab)?.read();

  bool hasRegistration(Workspace workspace, WorkspaceTabRecord tab) =>
      _owners[(workspace.id, tab.id, tab.kind)]?.isNotEmpty == true;

  /// A deferred PDF extraction may await the already-open document.
  /// Recheck the exact registration after every asynchronous boundary.
  Future<McpPreviewSnapshot?> snapshotAsync(
    Workspace workspace,
    WorkspaceTabRecord tab,
  ) async {
    final owner = _findOwner(workspace, tab);
    if (owner == null) return null;
    final initial = owner.read();
    if (initial != null) return initial;
    await owner.prepare?.call();
    if (!identical(owner, _findOwner(workspace, tab))) return null;
    return owner.read();
  }

  void clear() => _owners.clear();

  Future<McpPreviewInspection?> searchPdf(
    Workspace workspace, WorkspaceTabRecord tab, Map arguments,
  ) async {
    if (tab.kind != WorkspaceTabKind.pdf) return null;
    final owner = _findOwner(workspace, tab);
    if (owner == null || owner.searchPdf == null) return null;
    final inspection = await owner.searchPdf!(arguments);
    if (inspection == null) return null;
    bool live() => identical(owner, _findOwner(workspace, tab)) && inspection.isCurrent();
    if (!live()) return null;
    return (result: inspection.result, isCurrent: live);
  }
}
