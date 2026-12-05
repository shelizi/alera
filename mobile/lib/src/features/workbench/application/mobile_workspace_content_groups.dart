import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';

enum MobileContentRowKind { directory, file, match }

/// Stable display identity. Match indexes always address the original,
/// append-only result snapshot, not the position in the displayed list.
class MobileContentResultRow {
  const MobileContentResultRow({
    required this.kind,
    required this.key,
    required this.path,
    required this.label,
    required this.depth,
    required this.matchCount,
    this.hitIndex,
    this.collapsed = false,
  });

  final MobileContentRowKind kind;
  final String key;
  final String path;
  final String label;
  final int depth;
  final int matchCount;
  final int? hitIndex;
  final bool collapsed;
}

String mobileContentFileKey(String path) => 'workspace-content-file-$path';
String mobileContentDirectoryKey(String path) => 'workspace-content-dir-$path';
String mobileContentHitKey(int index) => 'workspace-content-hit-$index';

class _FileGroup {
  _FileGroup(this.path);

  final String path;
  final hits = <int>[];
}

class _DirectoryGroup {
  _DirectoryGroup(this.path, this.name);

  final String path;
  final String name;
  final directories = <String, _DirectoryGroup>{};
  final files = <(_FileGroup, String)>[];
  int matchCount = 0;
}

/// Build once per received immutable result snapshot. Only the lightweight
/// visible-row projection is rebuilt on collapse or Tree/List changes.
class MobileContentGroups {
  MobileContentGroups(List<MobileWorkspaceContentHit> items) {
    for (var i = 0; i < items.length; i++) {
      final path = items[i].relativePath;
      _files.putIfAbsent(path, () => _FileGroup(path)).hits.add(i);
    }
  }

  final _files = <String, _FileGroup>{};
  _DirectoryGroup? _tree;

  int get fileCount => _files.length;

  // An unusually deep repository must not cause unbounded recursion or
  // indentation. Preserve the remaining relative path in the file label.
  static const maxTreeDepth = 12;

  _DirectoryGroup _buildTree() {
    final root = _DirectoryGroup('', '');
    for (final file in _files.values) {
      final parts = file.path.split('/');
      var node = root;
      node.matchCount += file.hits.length;
      var prefix = '';
      var i = 0;
      while (i < parts.length - 1 && i < maxTreeDepth) {
        final part = parts[i];
        prefix = prefix.isEmpty ? part : '$prefix/$part';
        final path = prefix;
        node = node.directories.putIfAbsent(
          part,
          () => _DirectoryGroup(path, part),
        );
        node.matchCount += file.hits.length;
        i++;
      }
      node.files.add((file, parts.skip(i).join('/')));
    }
    return root;
  }

  List<MobileContentResultRow> rows({
    required bool tree,
    required bool Function(String key) isCollapsed,
  }) {
    final rows = <MobileContentResultRow>[];

    void appendFile(_FileGroup file, String label, int depth) {
      final key = mobileContentFileKey(file.path);
      final collapsed = isCollapsed(key);
      rows.add(
        MobileContentResultRow(
          kind: MobileContentRowKind.file,
          key: key,
          path: file.path,
          label: label,
          depth: depth,
          matchCount: file.hits.length,
          collapsed: collapsed,
        ),
      );
      if (collapsed) return;
      for (final index in file.hits) {
        rows.add(
          MobileContentResultRow(
            kind: MobileContentRowKind.match,
            key: mobileContentHitKey(index),
            path: file.path,
            label: '',
            depth: depth + 1,
            matchCount: 1,
            hitIndex: index,
          ),
        );
      }
    }

    void appendDirectory(_DirectoryGroup node, int depth) {
      final root = node.path.isEmpty;
      if (!root) {
        final key = mobileContentDirectoryKey(node.path);
        final collapsed = isCollapsed(key);
        rows.add(
          MobileContentResultRow(
            kind: MobileContentRowKind.directory,
            key: key,
            path: node.path,
            label: node.name,
            depth: depth,
            matchCount: node.matchCount,
            collapsed: collapsed,
          ),
        );
        if (collapsed) return;
      }
      final childDepth = root ? depth : depth + 1;
      for (final child in node.directories.values) {
        appendDirectory(child, childDepth);
      }
      for (final (file, label) in node.files) {
        appendFile(file, label, childDepth);
      }
    }

    if (tree) {
      appendDirectory(_tree ??= _buildTree(), 0);
    } else {
      for (final file in _files.values) {
        appendFile(file, file.path, 0);
      }
    }
    return List.unmodifiable(rows);
  }
}
