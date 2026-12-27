/// One line of a list grouped by the slashes in the names. A line without a
/// [value] only leads to the ones below it.
typedef PathTreeRow<T> = ({String name, String path, int depth, T? value});

/// Lists [items] below the folders of their paths. Folders come first, and a
/// folder without a file of its own is joined with the only one in it when
/// [compact] is set.
List<PathTreeRow<T>> pathTree<T>(
  Iterable<(String, T)> items, {
  bool compact = false,
}) {
  final root = _Node<T>('');
  for (final (path, value) in items) {
    var node = root;
    for (final part in path.split('/')) {
      if (part.isNotEmpty) {
        node = node.children.putIfAbsent(part, () => _Node(part));
      }
    }
    node.values.add(value);
  }
  final rows = <PathTreeRow<T>>[];
  void list(_Node<T> parent, String path, int depth) {
    final nodes = [...parent.children.values]
      ..sort((a, b) {
        final folders = (a.children.isEmpty ? 1 : 0).compareTo(
          b.children.isEmpty ? 1 : 0,
        );
        return folders != 0 ? folders : a.name.compareTo(b.name);
      });
    for (var node in nodes) {
      var name = node.name;
      while (compact &&
          node.values.isEmpty &&
          node.children.length == 1 &&
          node.children.values.single.children.isNotEmpty) {
        node = node.children.values.single;
        name = '$name/${node.name}';
      }
      final full = path.isEmpty ? name : '$path/$name';
      if (node.values.isEmpty) {
        rows.add((name: name, path: full, depth: depth, value: null));
      }
      for (final value in node.values) {
        rows.add((name: name, path: full, depth: depth, value: value));
      }
      list(node, full, depth + 1);
    }
  }

  list(root, '', 0);
  return rows;
}

class _Node<T>(final String name) {
  final values = <T>[];
  final children = <String, _Node<T>>{};
}
