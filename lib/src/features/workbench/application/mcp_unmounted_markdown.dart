import 'workspace_file_service.dart';
import '../domain/workspace.dart';
import '../domain/workspace_tab_record.dart';

/// An explicitly requested fallback for an existing, unmounted Markdown
/// Tab. No widget, renderer, editor session, or navigation is created.
/// The caller must revalidate the exact live Tab across every await.
Future<({String text, bool dirty})?> readUnmountedMarkdownSnapshot({
  required Workspace workspace,
  required WorkspaceTabRecord tab,
  required WorkspaceFileService files,
  required EditorSessionRegistry editors,
  required bool Function() isCurrent,
}) async {
  const maxBytes = 4 * 1024 * 1024;
  const maxChars = 2 * 1024 * 1024;
  final path = tab.filePath;
  if (tab.kind != WorkspaceTabKind.markdownViewer || path == null ||
      workspace.id != tab.workspaceId || !workspace.isActive ||
      workspace.isArchived || !isCurrent()) return null;
  ({bool hasDirty, String? text}) dirty() => editors.dirtySnapshotForMcpPath(
      workspacePath: workspace.path, relativePath: path);
  final before = dirty();
  if (before.hasDirty) {
    final text = before.text;
    return text != null && text.length <= maxChars && isCurrent()
        ? (text: text, dirty: true) : null;
  }
  try {
    final resolved = await files.resolveWorkspaceFilePath(
      workspacePath: workspace.path, relativePath: path,
    );
    if (!isCurrent() || dirty().hasDirty || resolved.length < 0 ||
        resolved.length > maxBytes) return null;
    final file = await files.readTextFile(workspacePath: workspace.path, relativePath: path);
    if (!isCurrent() || dirty().hasDirty || file.size != BigInt.from(resolved.length) ||
        file.content.length > maxChars) return null;
    final fresh = await files.resolveWorkspaceFilePath(
      workspacePath: workspace.path, relativePath: path,
    );
    if (!isCurrent() || dirty().hasDirty || fresh.path != resolved.path ||
        fresh.length != resolved.length || fresh.modifiedMicros != resolved.modifiedMicros) {
      return null;
    }
    return (text: file.content, dirty: false);
  } catch (_) {
    return null;
  }
}
