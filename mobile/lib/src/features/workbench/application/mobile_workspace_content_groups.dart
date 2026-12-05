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
  final listRows = <int, MobileContentResultRow>{};
  final treeRows = <int, MobileContentResultRow>{};
}

MobileContentResultRow _matchRow(
  _FileGroup file,
  int offset,
  int depth,
  bool tree,
) {
  final cache = tree ? file.treeRows : file.listRows;
  return cache.putIfAbsent(offset, () {
    final index = file.hits[offset];
    return MobileContentResultRow(
      kind: MobileContentRowKind.match,
      key: mobileContentHitKey(index),
      path: file.path,
      label: '',
      depth: depth + 1,
      matchCount: 1,
      hitIndex: index,
    );
  });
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
  final _hitLocations = <(_FileGroup, int)>[];
  MobileContentRowIndex? _activeIndex;

  int get fileCount => _files.length;
  int get hitCount => _hitLocations.length;

  void append(Iterable<MobileWorkspaceContentHit> items) {
    for (final hit in items) {
      final path = hit.relativePath;
      final file = _files.putIfAbsent(path, () => _FileGroup(path));
      final index = _hitLocations.length;
      _hitLocations.add((file, file.hits.length));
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
      _activeIndex?._appendHit(file);
    }
  }

  /// Keep only the currently displayed weighted index. Switching views
  /// builds group nodes (not matching rows); subsequent appends are local.
  MobileContentRowIndex indexedRows({
    required bool tree,
    required bool Function(String key) isCollapsed,
  }) {
    if (tree) _tree ??= _buildTree();
    final index = MobileContentRowIndex._(this, tree, isCollapsed);
    _activeIndex = index;
    for (final file in _files.values) {
      index._attachFile(file);
    }
    return index;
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
      for (var i = 0; i < file.hits.length; i++) {
        rows.add(_matchRow(file, i, depth, tree));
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

/// Fenwick tree over append-only sibling groups. Weights are visible row
/// counts, not hit counts. Appending a sibling or changing its weight updates
/// O(log siblings) cells without shifting existing group or hit positions.
class _WeightedChildren {
  final nodes = <_RowIndexNode>[];
  final _weights = <int>[0];

  int prefix(int count) {
    var sum = 0;
    for (var i = count; i > 0; i -= i & -i) {
      sum += _weights[i];
    }
    return sum;
  }

  int get total => prefix(nodes.length);

  void append(_RowIndexNode node) {
    nodes.add(node);
    final i = nodes.length;
    _weights.add(prefix(i - 1) - prefix(i - (i & -i)) + node.visibleCount);
  }

  void adjust(int position, int delta) {
    for (var i = position + 1; i < _weights.length; i += i & -i) {
      _weights[i] += delta;
    }
  }

  // Find the child containing a zero-based visible row offset.
  (_RowIndexNode, int) locate(int offset) {
    var position = 0;
    var bit = 1 << (nodes.length.bitLength - 1);
    while (bit > 0) {
      final next = position + bit;
      if (next <= nodes.length && _weights[next] <= offset) {
        position = next;
        offset -= _weights[next];
      }
      bit >>= 1;
    }
    return (nodes[position], offset);
  }

  void rebuild() {
    _weights.fillRange(0, _weights.length, 0);
    for (var i = 1; i < _weights.length; i++) {
      _weights[i] += nodes[i - 1].visibleCount;
      final next = i + (i & -i);
      if (next < _weights.length) _weights[next] += _weights[i];
    }
  }
}

class _RowIndexNode {
  _RowIndexNode({
    required this.path,
    required this.label,
    required this.depth,
    required this.parent,
    required this.position,
    required this.collapsed,
    this.file,
    this.directory,
  });

  final String path;
  final String label;
  final int depth;
  final _RowIndexNode? parent;
  final int position;
  final _FileGroup? file;
  final _DirectoryGroup? directory;
  late final directories = _WeightedChildren();
  late final files = _WeightedChildren();
  bool collapsed;
  int hitCount = 0;

  bool get isRoot => parent == null;
  bool get isFile => file != null;
  late final String key = isFile
      ? mobileContentFileKey(path)
      : mobileContentDirectoryKey(path);
  int get matchCount => isFile ? hitCount : (directory?.matchCount ?? 0);
  int get visibleCount {
    if (collapsed && !isRoot) return 1;
    if (isFile) return 1 + hitCount;
    return (isRoot ? 0 : 1) + directories.total + files.total;
  }

  _WeightedChildren childrenFor(_RowIndexNode child) =>
      child.isFile ? files : directories;
}

/// Virtual row projection for the active search view. Only group nodes and
/// sibling weights are stored up front. A matching row is materialized on
/// demand by index; stable keys resolve back through the same weighted tree.
class MobileContentRowIndex {
  MobileContentRowIndex._(this._groups, this.tree, this._isCollapsed)
    : _root = _RowIndexNode(
        path: '',
        label: '',
        depth: -1,
        parent: null,
        position: 0,
        collapsed: false,
      );

  final MobileContentGroups _groups;
  final bool tree;
  final bool Function(String key) _isCollapsed;
  final _RowIndexNode _root;
  final _nodes = <String, _RowIndexNode>{};

  int get length => _root.visibleCount;
  int get groupCount => _nodes.length;

  /// Diagnostic count for the lazy match-row cache of this view.
  int get materializedMatchRowCount => _groups._files.values.fold(
    0,
    (count, file) =>
        count + (tree ? file.treeRows.length : file.listRows.length),
  );

  void _propagate(_RowIndexNode node, int before) {
    var delta = node.visibleCount - before;
    while (delta != 0 && node.parent != null) {
      final parent = node.parent!;
      final oldParentCount = parent.visibleCount;
      parent.childrenFor(node).adjust(node.position, delta);
      node = parent;
      delta = node.visibleCount - oldParentCount;
    }
  }

  void _insert(_RowIndexNode parent, _RowIndexNode node) {
    final before = parent.visibleCount;
    parent.childrenFor(node).append(node);
    _nodes[node.key] = node;
    _propagate(parent, before);
  }

  _RowIndexNode _attachFile(_FileGroup file) {
    var parent = _root;
    if (tree) {
      for (final directory in file.ancestors!.skip(1)) {
        final key = mobileContentDirectoryKey(directory.path);
        var node = _nodes[key];
        if (node == null) {
          node = _RowIndexNode(
            path: directory.path,
            label: directory.name,
            depth: parent.depth + 1,
            parent: parent,
            position: parent.directories.nodes.length,
            collapsed: _isCollapsed(key),
            directory: directory,
          );
          _insert(parent, node);
        }
        parent = node;
      }
    }
    final key = mobileContentFileKey(file.path);
    final node = _RowIndexNode(
      path: file.path,
      label: parent.isRoot
          ? file.path
          : file.path.substring(parent.path.length + 1),
      depth: parent.depth + 1,
      parent: parent,
      position: parent.files.nodes.length,
      collapsed: _isCollapsed(key),
      file: file,
    )..hitCount = file.hits.length;
    _insert(parent, node);
    return node;
  }

  void _appendHit(_FileGroup file) {
    final node = _nodes[mobileContentFileKey(file.path)];
    if (node == null) {
      _attachFile(file);
      return;
    }
    final before = node.visibleCount;
    node.hitCount++;
    _propagate(node, before);
  }

  void setCollapsed(String key, bool collapsed) {
    final node = _nodes[key];
    if (node == null || node.collapsed == collapsed) return;
    final before = node.visibleCount;
    node.collapsed = collapsed;
    _propagate(node, before);
  }

  /// Bulk changes are linear in group nodes, never matching rows.
  void refreshCollapseState() {
    void rebuild(_RowIndexNode node) {
      if (!node.isRoot) node.collapsed = _isCollapsed(node.key);
      if (node.isFile) return;
      for (final child in node.directories.nodes) {
        rebuild(child);
      }
      for (final child in node.files.nodes) {
        rebuild(child);
      }
      node.directories.rebuild();
      node.files.rebuild();
    }

    rebuild(_root);
  }

  MobileContentResultRow rowAt(int index) {
    if (index < 0 || index >= length) {
      throw RangeError.index(index, this, 'index', null, length);
    }
    var node = _root;
    while (true) {
      if (!node.isRoot) {
        if (index == 0) {
          return MobileContentResultRow(
            kind: node.isFile
                ? MobileContentRowKind.file
                : MobileContentRowKind.directory,
            key: node.key,
            path: node.path,
            label: node.label,
            depth: node.depth,
            matchCount: node.matchCount,
            collapsed: node.collapsed,
          );
        }
        index--;
      }
      if (node.isFile) {
        return _matchRow(node.file!, index, node.depth, tree);
      }
      final directoryCount = node.directories.total;
      final (_RowIndexNode child, int offset) = index < directoryCount
          ? node.directories.locate(index)
          : node.files.locate(index - directoryCount);
      node = child;
      index = offset;
    }
  }

  int? indexOf(String key) {
    var node = _nodes[key];
    var offset = 0;
    const hitPrefix = 'workspace-content-hit-';
    if (node == null && key.startsWith(hitPrefix)) {
      final index = int.tryParse(key.substring(hitPrefix.length));
      if (index == null ||
          index < 0 ||
          index >= _groups.hitCount ||
          key != mobileContentHitKey(index)) {
        return null;
      }
      final (file, position) = _groups._hitLocations[index];
      node = _nodes[mobileContentFileKey(file.path)];
      if (node == null || node.collapsed || position >= node.hitCount) {
        return null;
      }
      offset = position + 1;
    }
    if (node == null) return null;
    var current = node;
    while (current.parent != null) {
      final parent = current.parent!;
      if (parent.collapsed) return null;
      offset +=
          (parent.isRoot ? 0 : 1) +
          (current.isFile ? parent.directories.total : 0) +
          parent.childrenFor(current).prefix(current.position);
      current = parent;
    }
    return offset;
  }
}
