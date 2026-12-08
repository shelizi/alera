import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Only mounted owners may expose their currently loaded Git Diff snapshot.
/// Never reload Git, open another file, or read a stale closed tab.
final mcpGitDiffRegistryProvider = Provider<McpGitDiffRegistry>((ref) {
  final registry = McpGitDiffRegistry();
  ref.onDispose(registry.clear);
  return registry;
});

final class McpGitDiffRegistry {
  final _owners = <(String, String), Map<Object, String? Function()>>{};

  void register(
    String workspaceId,
    String tabId,
    Object owner,
    String? Function() snapshot,
  ) {
    (_owners[(workspaceId, tabId)] ??= {})[owner] = snapshot;
  }

  void unregister(String workspaceId, String tabId, Object owner) {
    final key = (workspaceId, tabId);
    final owners = _owners[key];
    owners?.remove(owner);
    if (owners?.isEmpty == true) _owners.remove(key);
  }

  ({String text, bool dirty})? snapshot(String workspaceId, String tabId) {
    final owners = _owners[(workspaceId, tabId)];
    if (owners == null || owners.length != 1) return null;
    final text = owners.values.single();
    return text == null ? null : (text: text, dirty: false);
  }

  void clear() => _owners.clear();
}

/// Project exactly the patch already loaded by Classic. This is the current
/// preview, not a new diff, full-file text or unsaved editable diff contents.
String? projectMcpGitDiff(GitDiffResult result) {
  const maxChars = 2 * 1024 * 1024;
  final buffer = StringBuffer();
  if (result.truncated) buffer.writeln('[Loaded preview truncated]');
  if (result.files.isEmpty) buffer.writeln('[No loaded changes]');
  for (final file in result.files) {
    buffer.writeln('File: ${file.path} [${file.area.key}]');
    if (file.oldPath != null) buffer.writeln('Old path: ${file.oldPath}');
    if (file.sourceLabel != null) buffer.writeln('Source: ${file.sourceLabel}');
    if (file.isBinary) buffer.writeln('[Binary file]');
    if (file.isLarge || file.truncated || file.linePreviewTruncated) {
      buffer.writeln('[Loaded file preview incomplete]');
    }
    if (buffer.length > maxChars) return null;
    for (final line in file.lines) {
      if (buffer.length + line.text.length + 1 > maxChars) return null;
      buffer.writeln(line.text);
    }
  }
  return buffer.toString();
}
