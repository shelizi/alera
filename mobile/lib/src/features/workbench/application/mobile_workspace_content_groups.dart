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
  // A file's path is split at most once, even when later pages add hits.
  List<_DirectoryGroup>? ancestors;
  final listRows = <MobileContentResultRow>[];
  final treeRows = <MobileContentResultRow>[];
}

class _DirectoryGroup {
  _DirectoryGroup(this.path, this.name);

  final String path;
  final String name;
  final directories = <String, _DirectoryGroup>{};
  final files = <(_FileGroup, String)>[];
  int matchCount = 0;
}

/// Append-only group model owned by one search generation. Each received
/// hit is assigned its immutable absolute index exactly once. Build the
/// directory hierarchy lazily, then update only the new hits' ancestors.
class MobileContentGroups {
  MobileContentGroups(List<MobileWorkspaceContentHit> items) {
    append(items);
  }

  final _files = <String, _FileGroup>{};
  _DirectoryGroup? _tree;
  int _hitCount = 0;

  int get fileCount => _files.length;
  int get hitCount => _hitCount;

  void append(Iterable<MobileWorkspaceContentHit> items) {
    for (final hit in items) {
      final path = hit.relativePath;
      final file = _files.putIfAbsent(path, () => _FileGroup(path));
      final index = _hitCount++;
      file.hits.add(index);
      // Once created, the tree shares the file group and the original hit
      // indexes. Do not walk all prior files when a page arrives in Tree mode.
      final root = _tree;
      if (root != null) {
        final ancestors = file.ancestors ??= _attachFile(root, file);
        for (final ancestor in ancestors) {
          ancestor.matchCount++;
        }
      }
    }
  }

  // An unusually deep repository must not cause unbounded recursion or
  // indentation. Preserve the remaining relative path in the file label.
  static const maxTreeDepth = 12;

  List<_DirectoryGroup> _attachFile(_DirectoryGroup root, _FileGroup file) {
    final parts = file.path.split('/');
    var node = root;
    final ancestors = [root];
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
      ancestors.add(node);
      i++;
    }
    node.files.add((file, parts.skip(i).join('/')));
    return ancestors;
  }

  _DirectoryGroup _buildTree() {
    final root = _DirectoryGroup('', '');
    for (final file in _files.values) {
      final ancestors = file.ancestors = _attachFile(root, file);
      for (final node in ancestors) {
        node.matchCount += file.hits.length;
      }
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
      // Match row data never changes for a given view. Reuse the allocated
      // row objects; allocate only newly visible hits. The flat projection
      // remains a fresh immutable list so Flutter can safely use old keys.
      final cached = tree ? file.treeRows : file.listRows;
      for (var i = cached.length; i < file.hits.length; i++) {
        final index = file.hits[i];
        cached.add(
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
      rows.addAll(cached);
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
