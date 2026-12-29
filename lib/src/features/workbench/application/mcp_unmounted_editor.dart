import 'dart:io';

import 'package:path/path.dart' as p;

import '../domain/workspace.dart';
import '../domain/workspace_tab_record.dart';
import 'untitled_draft_store.dart';
import 'workspace_file_service.dart';

typedef McpEditorSource = ({String? workspacePath, String? relativePath});

/// Resolve only the persisted open Editor's identity, never an MCP-supplied
/// path. A file the user dropped from outside the project stays private. Any
/// other external Editor is the explicitly opened file, not permission to
/// inspect any other file in its parent directory.
McpEditorSource? mcpEditorSource(Workspace workspace, WorkspaceTabRecord tab) {
  if (!workspace.isActive ||
      workspace.isArchived ||
      workspace.id != tab.workspaceId ||
      tab.kind != WorkspaceTabKind.editor ||
      tab.isMermanPreview ||
      tab.isPrivateFile)
    return null;
  if (tab.isUntitled) {
    if (tab.filePath != null || tab.externalFilePath != null) return null;
    return (workspacePath: null, relativePath: null);
  }
  final external = tab.externalFilePath;
  if (external != null) {
    if (tab.filePath != null ||
        !p.isAbsolute(external) ||
        external.contains('\u0000'))
      return null;
    final name = p.basename(external);
    if (name.isEmpty || name == '.' || name == '..') return null;
    return (workspacePath: p.dirname(external), relativePath: name);
  }
  final relative = tab.filePath;
  if (relative == null ||
      p.isAbsolute(relative) ||
      p.windows.isAbsolute(relative) ||
      relative.contains('\u0000') ||
      RegExp(r'^[a-zA-Z]:').hasMatch(relative) ||
      relative
          .replaceAll('\\', '/')
          .split('/')
          .any((part) => part.isEmpty || part == '.' || part == '..'))
    return null;
  return (workspacePath: workspace.path, relativePath: relative);
}

/// Read a clean unmounted native Editor's source or its own durable scratch
/// draft. Retained/live text is handled before this fallback; dirty native
/// versions without retained text, failed loads and mounted owners refuse it.
Future<({String text, bool dirty})?> readUnmountedEditorSnapshot({
  required Workspace workspace,
  required WorkspaceTabRecord tab,
  required WorkspaceFileService files,
  required EditorSessionRegistry editors,
  required UntitledDraftStore drafts,
  required int tabSize,
  required bool Function() isCurrent,
}) async {
  const maxBytes = 4 * 1024 * 1024;
  const maxChars = 2 * 1024 * 1024;
  final source = mcpEditorSource(workspace, tab);
  if (source == null || !isCurrent()) return null;
  final epoch = editors.mcpObservationEpoch;
  final before = editors.probeMcpEditorTab(
    tabId: tab.id,
    workspacePath: source.workspacePath,
    relativePath: source.relativePath,
  );
  if (!before.mayReadSource) return null;
  bool live() =>
      isCurrent() &&
      editors.mcpObservationEpoch == epoch &&
      editors.probeMcpEditorTab(
            tabId: tab.id,
            workspacePath: source.workspacePath,
            relativePath: source.relativePath,
          ) ==
          before;
  try {
    if (tab.isUntitled) {
      final text = await drafts.readForMcp(tab.id, maxBytes: maxBytes);
      if (text == null || text.length > maxChars || !live()) return null;
      return (text: text, dirty: text.isNotEmpty);
    }
    final path = source.relativePath!;
    // Match the Windows Editor's native Office-preview routing, not a text
    // decoder for Office containers. Other binary types are refused by FFI.
    if (Platform.isWindows &&
        const {
          'doc',
          'docx',
          'docm',
          'xls',
          'xlsx',
          'xlsm',
          'ppt',
          'pptx',
          'pptm',
        }.contains(p.extension(path).replaceFirst('.', '').toLowerCase()))
      return null;
    Future<ResolvedWorkspaceFile> resolve() => files.resolveWorkspaceFilePath(
      workspacePath: source.workspacePath!,
      relativePath: path,
    );
    final resolved = await resolve();
    if (!live() || resolved.length < 0 || resolved.length > maxBytes)
      return null;
    final text = await files.readEditorTextFile(
      workspacePath: source.workspacePath!,
      relativePath: path,
      tabSize: tabSize.clamp(1, 8).toInt(),
      encoding: before.requestedEncoding,
    );
    if (!live() ||
        text.size != BigInt.from(resolved.length) ||
        text.displayContent.length > maxChars)
      return null;
    final fresh = await resolve();
    if (!live() ||
        fresh.path != resolved.path ||
        fresh.length != resolved.length ||
        fresh.modifiedMicros != resolved.modifiedMicros)
      return null;
    return (text: text.displayContent, dirty: false);
  } catch (_) {
    return null;
  }
}
