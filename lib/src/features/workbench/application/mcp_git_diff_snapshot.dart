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
  // A parent branch comparison may be mounted before its selected patch.
  final _surfaces = <(String, String), Set<Object>>{};

  void markSurface(String workspaceId, String tabId, Object owner) =>
      (_surfaces[(workspaceId, tabId)] ??= {}).add(owner);

  void unmarkSurface(String workspaceId, String tabId, Object owner) {
    final key = (workspaceId, tabId);
    _surfaces[key]?.remove(owner);
    if (_surfaces[key]?.isEmpty == true) _surfaces.remove(key);
  }

  bool hasRegistration(String workspaceId, String tabId) =>
      _owners[(workspaceId, tabId)]?.isNotEmpty == true ||
      _surfaces[(workspaceId, tabId)]?.isNotEmpty == true;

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

  void clear() {
    _owners.clear();
    _surfaces.clear();
  }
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

/// Project a pinned comparison's immutable resident patches and file inventory.
/// The parent supplies the comparison already displayed; the cache supplies
/// only completed values for its exact repository, SHA pair and whitespace.
String? projectMcpBranchDiff({
  required GitCommitCompareResult comparison,
  required Map<(String?, String?), GitDiffResult> resident,
  required (String?, String?) selectedKey,
  GitDiffResult? selected,
}) {
  const maxChars = 2 * 1024 * 1024;
  const omitted =
      '[Snapshot size limit reached; some file names or previews omitted]\n';
  final buffer = StringBuffer(
    '[Pinned comparison: file names and loaded patch previews only]\n',
  );
  final budget = maxChars - omitted.length;
  final included = <(String?, String?)>{};
  var bounded = false;

  void append((String?, String?) key, GitDiffResult? result) {
    if (result == null || included.contains(key)) return;
    final patch = projectMcpGitDiff(result);
    if (patch == null || buffer.length + patch.length + 1 > budget) {
      bounded = true;
      return;
    }
    buffer.writeln(patch);
    included.add(key);
  }

  if (comparison.entries.any(
    (entry) => (entry.path, entry.oldPath) == selectedKey,
  )) {
    append(selectedKey, selected ?? resident[selectedKey]);
  }
  for (final entry in comparison.entries) {
    final key = (entry.path, entry.oldPath);
    if (key != selectedKey) append(key, resident[key]);
  }

  const heading = '\nCompared files (names only for unloaded previews):\n';
  if (buffer.length + heading.length <= budget) {
    buffer.write(heading);
    for (final entry in comparison.entries) {
      final key = (entry.path, entry.oldPath);
      final path = entry.oldPath != null && entry.oldPath != entry.path
          ? '${entry.oldPath} -> ${entry.path}'
          : entry.path;
      final line =
          '${entry.status.badge} $path'
          '${included.contains(key) ? ' [preview included]' : ' [preview not included]'}\n';
      if (buffer.length + line.length > budget) {
        bounded = true;
        break;
      }
      buffer.write(line);
    }
  } else {
    bounded = true;
  }
  if (bounded) buffer.write(omitted);
  return buffer.toString();
}
