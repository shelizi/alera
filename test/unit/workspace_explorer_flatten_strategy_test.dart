import 'dart:collection';

import 'package:alera/src/features/workbench/application/workspace_explorer_flatten_strategy.dart';
import 'package:alera/src/features/workbench/application/workspace_explorer_node_snapshots.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter/material.dart';
import 'package:flutter_directory_tree/flutter_directory_tree.dart' as tree;
import 'package:flutter_test/flutter_test.dart';

const _root = 'root';
const _placeholder = WorkspaceExplorerFlattenStrategy.placeholderPrefix;

final class _ReferenceFlatten extends tree.FlattenStrategy {
  const _ReferenceFlatten();

  @override
  List<tree.VisibleNode> flatten({
    required tree.TreeData data,
    required Set<String> expandedIds,
    String? filterQuery,
  }) => const tree.DefaultFlattenStrategy()
      .flatten(data: data, expandedIds: expandedIds, filterQuery: filterQuery)
      .where((row) => !row.id.startsWith(_placeholder))
      .toList(growable: false);
}

tree.TreeNode _node(
  String id,
  String parent, {
  List<String>? children,
  String? name,
  String? virtualPath,
}) => tree.TreeNode(
  id: id,
  name: name ?? id,
  type: id == _root
      ? tree.NodeType.root
      : children != null
      ? tree.NodeType.folder
      : tree.NodeType.file,
  parentId: parent,
  virtualPath: virtualPath ?? '/$id',
  sourcePath: '/repo/$id',
  entryId: children == null ? 'entry:$id' : null,
  childIds: children,
  isVirtual: id.startsWith(_placeholder),
  origin: tree.SelectionOrigin.direct,
);

tree.TreeData _data(Map<String, tree.TreeNode> nodes) => tree.TreeData(
  nodes: nodes,
  rootId: _root,
  visibleRootId: _root,
  omitContainerRowAtRoot: true,
);

Object _fields(tree.VisibleNode row) => (
  row.id,
  row.depth,
  row.name,
  row.type,
  row.hasChildren,
  row.virtualPath,
  row.entryId,
  row.isVirtual,
  row.sourcePath,
  row.origin,
);

void _expectRows(
  List<tree.VisibleNode> actual,
  List<tree.VisibleNode> expected,
) {
  expect(actual.map(_fields).toList(), expected.map(_fields).toList());
}

Map<String, tree.TreeNode> _fixture(int folders, int files) {
  final nodes = <String, tree.TreeNode>{};
  final rootChildren = <String>[];
  for (var i = 0; i < folders; i++) {
    final folder = 'dir-$i';
    rootChildren.add(folder);
    final ids = [for (var j = 0; j < files; j++) '$folder/file-$j.dart'];
    nodes[folder] = _node(folder, _root, children: ids);
    for (final id in ids) {
      nodes[id] = _node(id, folder);
    }
  }
  nodes[_root] = _node(_root, '', children: rootChildren);
  return nodes;
}

Map<String, tree.TreeNode> _wideRootFixture(int count) {
  final ids = [for (var i = 0; i < count; i++) 'file-$i.dart'];
  return {
    _root: _node(_root, '', children: ids),
    for (final id in ids) id: _node(id, _root),
  };
}

/// Put many expanded branches beneath two single-child wrappers.
Map<String, tree.TreeNode> _nestedFixture(int folders, int files) {
  final nodes = _fixture(folders, files);
  final dirs = nodes[_root]!.childIds;
  for (final id in dirs) {
    nodes[id] = _node(id, 'inner', children: nodes[id]!.childIds);
  }
  nodes['inner'] = _node('inner', 'outer', children: dirs);
  nodes['outer'] = _node('outer', _root, children: ['inner']);
  nodes[_root] = _node(_root, '', children: ['outer']);
  return nodes;
}

Map<String, tree.TreeNode> _pathLookupFixture(
  int folders,
  int files, {
  required bool wideRoot,
}) {
  final nodes = _nestedFixture(folders, files);
  nodes['outer'] = _node('outer', 'shell-1', children: ['inner']);
  nodes['shell-1'] = _node('shell-1', 'shell-0', children: ['outer']);
  nodes['shell-0'] = _node('shell-0', _root, children: ['shell-1']);
  final rootIds = ['shell-0'];
  if (wideRoot) {
    for (var i = 0; i < 2200; i++) {
      final id = 'root-file-$i';
      rootIds.add(id);
      nodes[id] = _node(id, _root);
    }
  }
  nodes[_root] = _node(_root, '', children: rootIds);
  return nodes;
}

Set<String> _pathExpanded(Map<String, tree.TreeNode> nodes) => {
  'shell-0',
  'shell-1',
  'outer',
  'inner',
  ...nodes['inner']!.childIds,
};

/// Count actual child-list element reads, without changing list membership.
final class _CountedChildIds extends ListBase<String> {
  _CountedChildIds(Iterable<String> ids) : _ids = List.unmodifiable(ids);
  final List<String> _ids;
  int reads = 0;
  int containsCalls = 0;

  @override
  int get length => _ids.length;

  @override
  set length(int value) => throw UnsupportedError('Immutable child IDs');

  @override
  String operator [](int index) {
    reads++;
    return _ids[index];
  }

  @override
  void operator []=(int index, String value) =>
      throw UnsupportedError('Immutable child IDs');

  @override
  bool contains(Object? element) {
    containsCalls++;
    for (var i = 0; i < length; i++) {
      if (this[i] == element) return true;
    }
    return false;
  }
}

final class _Harness {
  _Harness(Map<String, tree.TreeNode> nodes)
    : store = (WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
        ..replace(nodes.entries)) {
    data = _data(store.snapshot());
    strategy.prepareUpdate(data, store.takeChangedKeys());
    controller = tree.DirectoryTreeController(
      data: data,
      flattenStrategy: strategy,
      immutableVisibleRows: true,
      lazyLookupIndexes: true,
      selection: tree.SelectionController(mode: tree.SelectionMode.multi),
    );
    reference = tree.DirectoryTreeController(
      data: data,
      flattenStrategy: const _ReferenceFlatten(),
      lazyLookupIndexes: true,
      selection: tree.SelectionController(mode: tree.SelectionMode.multi),
    );
  }

  final WorkspaceExplorerNodeSnapshots<tree.TreeNode> store;
  final strategy = WorkspaceExplorerFlattenStrategy();
  late tree.TreeData data;
  late final tree.DirectoryTreeController controller;
  late final tree.DirectoryTreeController reference;

  void publish() {
    data = _data(store.snapshot());
    strategy.prepareUpdate(data, store.takeChangedKeys());
    controller.rebuild(data);
    reference.rebuild(data);
    check();
  }

  void expand(Iterable<String> ids) {
    controller.expansions.expandAll(ids);
    reference.expansions.expandAll(ids);
    check();
  }

  void collapse(String id) {
    controller.collapse(id);
    reference.collapse(id);
    check();
  }

  void select(String id) {
    controller.selectOnly(id);
    reference.selectOnly(id);
    check();
  }

  void filter(String query) {
    controller.filterQuery = query;
    reference.filterQuery = query;
    check();
  }

  void check() {
    _expectRows(controller.visibleNodes, reference.visibleNodes);
    expect(controller.expansions.expandedIds, reference.expansions.expandedIds);
    expect(controller.selection.selectedIds, reference.selection.selectedIds);
    for (var i = 0; i < controller.visibleNodes.length; i++) {
      expect(controller.indexOfNode(controller.visibleNodes[i].id), i);
    }
  }

  void dispose() {
    controller.dispose();
    reference.dispose();
  }
}

/// Count node lookups without changing the graph's immutable contents.
final class _CountedRootNodes extends MapBase<String, tree.TreeNode> {
  _CountedRootNodes(this.nodes, {this.countMembership = false});
  final Map<String, tree.TreeNode> nodes;
  final bool countMembership;
  int reads = 0;

  @override
  bool containsKey(Object? key) {
    if (!countMembership) return super.containsKey(key);
    reads++;
    return nodes.containsKey(key);
  }

  @override
  tree.TreeNode? operator [](Object? key) {
    reads++;
    return nodes[key];
  }

  @override
  Iterable<String> get keys => nodes.keys;

  @override
  int get length => nodes.length;

  @override
  void operator []=(String key, tree.TreeNode value) =>
      throw UnsupportedError('Immutable test graph');

  @override
  tree.TreeNode? remove(Object? key) =>
      throw UnsupportedError('Immutable test graph');

  @override
  void clear() => throw UnsupportedError('Immutable test graph');
}

void main() {
  test('compact initial delta preserves ordered snapshots and later sparse handoff', () {
    final old = WorkspaceExplorerNodeSnapshots<int>();
    final next = WorkspaceExplorerNodeSnapshots<int>();
    void apply(
      WorkspaceExplorerNodeSnapshots<int> store,
      List<String> removed,
      List<(String, int)> changed, {
      required bool compact,
    }) {
      store.applyDelta(
        removed,
        changed,
        keyOf: (entry) => entry.$1,
        valueOf: (entry) => entry.$2,
        compactInitial: compact,
      );
    }

    final initial = [for (var i = 0; i < 700; i++) ('id-$i', i), ('id-3', 900)];
    final empty = next.snapshot();
    apply(next, ['missing'], [], compact: true);
    expect(next.snapshot(), same(empty));
    apply(old, ['missing', 'id-3'], initial, compact: false);
    apply(next, ['missing', 'id-3'], initial, compact: true);
    final before = next.snapshot();
    expect(before.keys.toList(), old.snapshot().keys.toList());
    expect(
      before.entries.map((e) => (e.key, e.value)).toList(),
      old.snapshot().entries.map((e) => (e.key, e.value)).toList(),
    );
    expect(before['id-3'], 900);
    expect(old.takeChangedKeys(), isNull);
    expect(next.takeChangedKeys(), isNull);
    expect(() => before['id-3'] = 4, throwsUnsupportedError);
    final removed = ['id-1', 'id-3', 'missing'];
    final changed = [('id-3', 33), ('id-2', 22), ('new', 1)];
    apply(old, removed, changed, compact: false);
    apply(next, removed, changed, compact: true);
    final after = next.snapshot();
    expect(
      after.entries.map((e) => (e.key, e.value)).toList(),
      old.snapshot().entries.map((e) => (e.key, e.value)).toList(),
    );
    expect(next.takeChangedKeys(), old.takeChangedKeys());
    expect(after.keys.toList().sublist(after.length - 2), ['id-3', 'new']);
    expect(before['id-1'], 1);
    expect(before['id-3'], 900);
    next.clear();
    final cleared = next.snapshot();
    expect(cleared, isEmpty);
    expect(next.takeChangedKeys(), isNull);
    // Empty graph with a known published delta must retain exact keys,
    // not introduce a full invalidation.
    apply(next, [], [('fresh', 1)], compact: true);
    expect(next.snapshot()['fresh'], 1);
    expect(next.takeChangedKeys(), {'fresh'});
    next.replace(initial.map((e) => MapEntry(e.$1, e.$2)));
    expect(next.takeChangedKeys(), isNull);
    expect(next.snapshot().keys.toList(), before.keys.toList());
    expect(next.snapshot()['id-3'], 900);
    expect(cleared, isEmpty);
    expect(after['id-3'], 33);
  });

  test(
    'benchmark compact initial decoded graph publication',
    () {
      for (final shape in ['wide-root', 'restored-mixed']) {
        final seed = shape == 'wide-root'
            ? _wideRootFixture(40000)
            : _fixture(2000, 20);
        final decoded = [
          for (final n in seed.values)
            native.WorkspaceExplorerTreeNode(
              id: n.id,
              name: n.name,
              kind: switch (n.type) {
                tree.NodeType.root => native.WorkspaceExplorerTreeNodeKind.root,
                tree.NodeType.folder =>
                  native.WorkspaceExplorerTreeNodeKind.folder,
                _ => native.WorkspaceExplorerTreeNodeKind.file,
              },
              parentId: n.parentId,
              virtualPath: n.virtualPath,
              sourcePath: n.sourcePath ?? '/repo/${n.id}',
              entryId: n.entryId,
              childIds: n.childIds,
              isExpanded: n.id == _root,
              isVirtual: n.isVirtual,
            ),
        ];
        tree.TreeNode convert(native.WorkspaceExplorerTreeNode n) =>
            tree.TreeNode(
              id: n.id,
              name: n.name,
              type: switch (n.kind) {
                native.WorkspaceExplorerTreeNodeKind.root => tree.NodeType.root,
                native.WorkspaceExplorerTreeNodeKind.folder =>
                  tree.NodeType.folder,
                native.WorkspaceExplorerTreeNodeKind.file => tree.NodeType.file,
              },
              parentId: n.parentId,
              virtualPath: n.virtualPath,
              sourcePath: n.sourcePath,
              entryId: n.entryId,
              childIds: n.childIds,
              isExpanded: n.isExpanded,
              isVirtual: n.isVirtual,
            );
        final expanded = {
          _root,
          if (shape != 'wide-root') ...seed[_root]!.childIds,
        };
        final expectedGraph = Map<String, tree.TreeNode>.fromEntries(
          decoded.map((n) => MapEntry(n.id, convert(n))),
        );
        final expected = const _ReferenceFlatten().flatten(
          data: _data(expectedGraph),
          expandedIds: expanded,
        );
        ({int build, int publish}) run(bool compact) {
          final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
            ..clear();
          final flatten = WorkspaceExplorerFlattenStrategy();
          final controller = tree.DirectoryTreeController(
            data: _data({_root: _node(_root, '', children: [])}),
            flattenStrategy: flatten,
            immutableVisibleRows: true,
            lazyLookupIndexes: true,
            trackExpansionChanges: true,
            incrementalStateRetention: true,
          );
          final clock = Stopwatch()..start();
          store.applyDelta(
            const <String>[],
            decoded,
            keyOf: (node) => node.id,
            valueOf: convert,
            compactInitial: compact,
          );
          final graph = store.snapshot();
          final changed = store.takeChangedKeys();
          clock.stop();
          final build = clock.elapsedMicroseconds;
          expect(changed, isNull);
          try {
            clock
              ..reset()
              ..start();
            final data = _data(graph);
            flatten.prepareUpdate(data, changed);
            controller.rebuild(data, changedNodeIds: changed);
            controller.expansions.expandAll(expanded);
            final last = controller.visibleNodes.last;
            final at = controller.indexOfNode(last.id);
            clock.stop();
            final publish = clock.elapsedMicroseconds;
            expect(at, expected.length - 1);
            _expectRows(controller.visibleNodes, expected);
            expect(graph.length, decoded.length);
            expect(graph.keys.toList(), expectedGraph.keys.toList());
            return (build: build, publish: publish);
          } finally {
            controller.dispose();
          }
        }

        run(false);
        run(true);
        final before = <({int build, int publish})>[];
        final after = <({int build, int publish})>[];
        for (var i = 0; i < 7; i++) {
          for (final compact in i.isEven ? [false, true] : [true, false]) {
            (compact ? after : before).add(run(compact));
          }
        }
        double median(Iterable<int> samples) {
          final values = samples.toList()..sort();
          return values[3] / 1000;
        }

        // ignore: avoid_print
        print(
          'Initial graph shape=$shape nodes=${decoded.length} delta=${median(before.map((s) => s.build))}->${median(after.map((s) => s.build))} publish=${median(before.map((s) => s.publish))}->${median(after.map((s) => s.publish))} total=${median(before.map((s) => s.build + s.publish))}->${median(after.map((s) => s.build + s.publish))}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  test(
    'sparse retention avoids full expanded and selected membership reads',
    () {
      final seed = _fixture(2000, 20);
      final ids = seed[_root]!.childIds;
      final changed = 'dir-100/file-0.dart';
      final selected = seed.keys.where((id) => id != _root).toList();
      final updated = Map<String, tree.TreeNode>.of(seed)
        ..[changed] = seed[changed]!.copyWith(name: 'changed');
      ({int reads, int rows}) run(bool incremental) {
        final strategy = WorkspaceExplorerFlattenStrategy();
        final controller = tree.DirectoryTreeController(
          data: _data(Map.unmodifiable(seed)),
          flattenStrategy: strategy,
          selection: tree.SelectionController(mode: tree.SelectionMode.multi),
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
          trackExpansionChanges: true,
          incrementalStateRetention: incremental,
        );
        try {
          controller.expansions.expandAll(ids);
          controller.selection.addAll(selected);
          controller.rebuild(controller.data);
          final before = controller.visibleNodes;
          final counted = _CountedRootNodes(
            Map.unmodifiable(updated),
            countMembership: true,
          );
          final data = _data(counted);
          strategy.prepareUpdate(data, {changed});
          controller.rebuild(data, changedNodeIds: {changed});
          final reads = counted.reads;
          final actualSelected = controller.selection.selectedIds;
          expect(actualSelected.length, selected.length);
          expect(selected.every(actualSelected.contains), isTrue);
          expect(ids.every(controller.expansions.expandedIds.contains), isTrue);
          expect(controller.visibleNodes.last, same(before.last));
          _expectRows(
            controller.visibleNodes,
            const _ReferenceFlatten().flatten(
              data: data,
              expandedIds: controller.expansions.expandedIds,
            ),
          );
          return (reads: reads, rows: controller.visibleNodes.length);
        } finally {
          controller.dispose();
          controller.selection.dispose();
        }
      }

      final before = run(false);
      final after = run(true);
      expect(after.rows, before.rows);
      expect(before.reads, greaterThanOrEqualTo(44000));
      expect(after.reads, lessThan(200));
      // ignore: avoid_print
      print('State retention graph reads ${before.reads}->${after.reads}');
    },
  );

  test(
    'benchmark sparse controller state retention',
    () {
      for (final shape in [(2000, 20), (10000, 4)]) {
        final (folders, files) = shape;
        final seed = _fixture(folders, files);
        final ids = seed[_root]!.childIds;
        final selected = seed.keys.where((id) => id != _root).toList();
        final finalNodes = Map<String, tree.TreeNode>.of(seed);
        final edits = <tree.TreeNode>[];
        for (var i = 0; i < 120; i++) {
          final folder = ids[(i * 127) % folders];
          final leaf = seed[folder]!.childIds[i % files];
          final next = seed[leaf]!.copyWith(name: 'retention-edit-$i');
          edits.add(next);
          finalNodes[leaf] = next;
        }
        final expected = const _ReferenceFlatten().flatten(
          data: _data(Map.unmodifiable(finalNodes)),
          expandedIds: ids.toSet(),
        );
        int run(bool incremental) {
          final strategy = WorkspaceExplorerFlattenStrategy();
          final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
            ..replace(seed.entries);
          final controller = tree.DirectoryTreeController(
            data: _data(store.snapshot()),
            flattenStrategy: strategy,
            selection: tree.SelectionController(mode: tree.SelectionMode.multi),
            immutableVisibleRows: true,
            lazyLookupIndexes: true,
            trackExpansionChanges: true,
            incrementalStateRetention: incremental,
          );
          void publish() {
            final next = _data(store.snapshot());
            final changed = store.takeChangedKeys();
            strategy.prepareUpdate(next, changed);
            controller.rebuild(next, changedNodeIds: changed);
          }

          controller.expansions.expandAll(ids);
          controller.selection.addAll(selected);
          publish();
          final watch = Stopwatch();
          var elapsed = 0;
          try {
            for (final edit in edits) {
              watch
                ..reset()
                ..start();
              store.put(edit.id, edit);
              publish();
              final row =
                  controller.visibleNodes[controller.indexOfNode(edit.id)];
              watch.stop();
              elapsed += watch.elapsedMicroseconds;
              expect(row.name, edit.name);
            }
            _expectRows(controller.visibleNodes, expected);
            final actualSelected = controller.selection.selectedIds;
            expect(actualSelected.length, selected.length);
            expect(selected.every(actualSelected.contains), isTrue);
            for (var i = 0; i < expected.length; i++) {
              expect(controller.indexOfNode(expected[i].id), i);
            }
            return elapsed;
          } finally {
            controller.dispose();
            controller.selection.dispose();
          }
        }

        run(false);
        run(true);
        final before = <int>[];
        final after = <int>[];
        for (var i = 0; i < 7; i++) {
          for (final incremental in i.isEven ? [false, true] : [true, false]) {
            (incremental ? after : before).add(run(incremental));
          }
        }
        before.sort();
        after.sort();
        // ignore: avoid_print
        print(
          'State retention folders=$folders selected=${selected.length} batches=120 before=${before[3] / 1000} after=${after[3] / 1000} speedup=${before[3] / after[3]}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  for (final folders in [320, 2000, 6000]) {
    test(
      'tracked expansion history safely invalidates cached rows (folders=$folders)',
      () {
        final seed = _fixture(folders, 20);
        final ids = seed[_root]!.childIds;
        final strategy = WorkspaceExplorerFlattenStrategy();
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        tree.TreeData snapshot() {
          final data = _data(store.snapshot());
          strategy.prepareUpdate(data, store.takeChangedKeys());
          return data;
        }

        final controller = tree.DirectoryTreeController(
          data: snapshot(),
          flattenStrategy: strategy,
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
          trackExpansionChanges: true,
        );
        addTearDown(controller.dispose);
        controller.expansions.expandAll(ids);
        final initial = controller.visibleNodes;
        final initialFields = initial.map(_fields).toList();
        final last = initial.last;
        void check() {
          final expected = const _ReferenceFlatten().flatten(
            data: controller.data,
            expandedIds: controller.expansions.expandedIds,
            filterQuery: controller.filterQuery.isEmpty
                ? null
                : controller.filterQuery,
          );
          _expectRows(controller.visibleNodes, expected);
          for (var i = 0; i < expected.length; i++) {
            expect(controller.indexOfNode(expected[i].id), i);
          }
        }

        final first = ids[0];
        final second = ids[1];
        controller.collapse(first);
        check();
        expect(controller.visibleNodes.last, same(last));
        controller.expansions.performBatch(() {
          controller.expand(first);
          controller.collapse(second);
          controller.expansions.toggle(first);
          controller.expansions.toggle(first);
        });
        check();
        expect(controller.visibleNodes.last, same(last));
        final leaf = seed[first]!.childIds.first;
        store.put(leaf, seed[leaf]!.copyWith(name: 'metadata edit'));
        controller.rebuild(snapshot());
        check();
        expect(controller.visibleNodes.last, same(last));

        // Removing an expanded folder is observed by retainWhere during
        // the controller's suppressed publication and not lost.
        final removedFolder = ids[2];
        final removed = seed[removedFolder]!.childIds;
        for (final id in removed) {
          store.remove(id);
        }
        store.remove(removedFolder);
        store.put(
          _root,
          seed[_root]!.copyWith(
            childIds: ids.where((id) => id != removedFolder).toList(),
          ),
        );
        controller.rebuild(snapshot());
        expect(controller.expansions.isExpanded(removedFolder), isFalse);
        check();
        // A large reset or journal wrap must rebuild from current membership.
        controller.expansions.collapseAll();
        check();
        controller.expansions.expandAll(ids.where((id) => id != removedFolder));
        check();
        controller.filterQuery = 'metadata edit';
        check();
        controller.expansions.toggle(first);
        controller.filterQuery = '';
        check();
        expect(initial.map(_fields).toList(), initialFields);

        // A caller supplying a plain set or a different tracked controller
        // cannot reuse the prior controller's live revision token.
        final plain = {first, ids.last};
        strategy.prepareUpdate(controller.data, const {});
        final rows = strategy.flatten(
          data: controller.data,
          expandedIds: plain,
        );
        _expectRows(
          rows,
          const _ReferenceFlatten().flatten(
            data: controller.data,
            expandedIds: plain,
          ),
        );
        final foreign = tree.ExpansionController(
          trackChanges: true,
          initiallyExpanded: {second, ids.last},
        );
        addTearDown(foreign.dispose);
        final foreignRows = strategy.flatten(
          data: controller.data,
          expandedIds: foreign.expandedIds,
        );
        _expectRows(
          foreignRows,
          const _ReferenceFlatten().flatten(
            data: controller.data,
            expandedIds: foreign.expandedIds,
          ),
        );
        final restored = strategy.flatten(
          data: controller.data,
          expandedIds: controller.expansions.expandedIds,
        );
        _expectRows(restored, controller.visibleNodes);
      },
    );
  }

  test(
    'benchmark journaled expansion invalidation',
    () {
      for (final shape in [(2000, 20), (10000, 4)]) {
        final (folders, files) = shape;
        final seed = _fixture(folders, files);
        final ids = seed[_root]!.childIds;
        final finalNodes = Map<String, tree.TreeNode>.of(seed);
        final edits = <tree.TreeNode>[];
        for (var i = 0; i < 120; i++) {
          final folder = ids[(i * 127) % folders];
          final leaf = seed[folder]!.childIds[i % files];
          final next = seed[leaf]!.copyWith(name: 'journal-edit-$i');
          edits.add(next);
          finalNodes[leaf] = next;
        }
        final expected = const _ReferenceFlatten().flatten(
          data: _data(Map.unmodifiable(finalNodes)),
          expandedIds: ids.toSet(),
        );
        ({int metadata, int toggle}) run(bool track) {
          final strategy = WorkspaceExplorerFlattenStrategy();
          final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
            ..replace(seed.entries);
          tree.TreeData snapshot() {
            final data = _data(store.snapshot());
            strategy.prepareUpdate(data, store.takeChangedKeys());
            return data;
          }

          final controller = tree.DirectoryTreeController(
            data: snapshot(),
            flattenStrategy: strategy,
            immutableVisibleRows: true,
            lazyLookupIndexes: true,
            trackExpansionChanges: track,
          );
          controller.expansions.expandAll(ids);
          final watch = Stopwatch();
          var metadata = 0;
          var toggle = 0;
          try {
            for (var i = 0; i < edits.length; i++) {
              final edit = edits[i];
              final folder = ids[(i * 127) % folders];
              watch
                ..reset()
                ..start();
              store.put(edit.id, edit);
              controller.rebuild(snapshot());
              final row =
                  controller.visibleNodes[controller.indexOfNode(edit.id)];
              watch.stop();
              metadata += watch.elapsedMicroseconds;
              expect(row.name, edit.name);
              watch
                ..reset()
                ..start();
              controller.collapse(folder);
              final absent = controller.indexOfNode(edit.id);
              controller.expand(folder);
              final present = controller.indexOfNode(edit.id);
              watch.stop();
              toggle += watch.elapsedMicroseconds;
              expect(absent, -1);
              expect(present, greaterThanOrEqualTo(0));
            }
            _expectRows(controller.visibleNodes, expected);
            for (var i = 0; i < expected.length; i++) {
              expect(controller.indexOfNode(expected[i].id), i);
            }
            return (metadata: metadata, toggle: toggle);
          } finally {
            controller.dispose();
          }
        }

        run(false);
        run(true);
        final before = <({int metadata, int toggle})>[];
        final after = <({int metadata, int toggle})>[];
        for (var i = 0; i < 7; i++) {
          for (final track in i.isEven ? [false, true] : [true, false]) {
            (track ? after : before).add(run(track));
          }
        }
        double median(Iterable<int> samples) {
          final sorted = samples.toList()..sort();
          return sorted[3] / 1000;
        }

        // ignore: avoid_print
        print(
          'Expansion journal folders=$folders files=${folders * files} batches=120 metadata=${median(before.map((s) => s.metadata))}->${median(after.map((s) => s.metadata))} toggles=${median(before.map((s) => s.toggle))}->${median(after.map((s) => s.toggle))}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  for (final nested in [false, true]) {
    for (final pathLookup in [false, true]) {
      test(
        'wide slot offsets survive expansion and structural changes (nested=$nested path=$pathLookup)',
        () {
          final seed = _wideRootFixture(3300);
          final parent = nested ? 'wide' : _root;
          final ids = List<String>.of(seed[_root]!.childIds);
          for (final id in ids) {
            seed[id] = _node(id, parent);
          }
          for (final at in [3, 7, 130, 2600]) {
            final folder = 'folder-$at';
            final leaves = [for (var j = 0; j < 5; j++) '$folder/leaf-$j'];
            ids.insert(at, folder);
            seed[folder] = _node(folder, parent, children: leaves);
            for (final leaf in leaves) {
              seed[leaf] = _node(leaf, folder);
            }
          }
          seed[parent] = _node(
            parent,
            nested ? _root : '',
            children: List.of(ids),
          );
          if (nested) seed[_root] = _node(_root, '', children: [parent]);
          final strategy = WorkspaceExplorerFlattenStrategy(
            singlePathLookup: pathLookup,
          );
          final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
            ..replace(seed.entries);
          final expanded = {if (nested) parent, 'folder-3', 'folder-130'};
          tree.TreeData data() {
            final next = _data(store.snapshot());
            strategy.prepareUpdate(next, store.takeChangedKeys());
            return next;
          }

          var current = data();
          List<tree.VisibleNode> check() {
            final rows = strategy.flatten(data: current, expandedIds: expanded);
            final expected = const _ReferenceFlatten().flatten(
              data: current,
              expandedIds: expanded,
            );
            _expectRows(rows, expected);
            final indexed = rows as tree.IndexedVisibleRows;
            for (var i = 0; i < expected.length; i++) {
              expect(indexed.indexOfVisibleNode(expected[i].id, current), i);
            }
            for (final index in [0, 1, 127, 128, 129, 258, rows.length - 5]) {
              final end = index + 5 < rows.length ? index + 5 : rows.length;
              _expectRows(
                rows.getRange(index, end).toList(),
                expected.sublist(index, end),
              );
            }
            expect(indexed.indexOfVisibleNode(_root, current), -1);
            expect(indexed.indexOfVisibleNode('absent', current), -1);
            return rows;
          }

          final initial = check();
          final initialFields = initial.map(_fields).toList();
          final last = initial.last;
          // Simultaneous same-block length changes with net-zero outer
          // length must update the intervening local offsets.
          expanded.remove('folder-3');
          expanded.add('folder-7');
          final shifted = check();
          expect(shifted.length, initial.length);
          expect(shifted.last, same(last));
          expect(
            (shifted as tree.IndexedVisibleRows).indexOfVisibleNode(
              'folder-3/leaf-0',
              current,
            ),
            -1,
          );
          expect(
            shifted.indexOfVisibleNode('folder-7/leaf-0', current),
            greaterThan(0),
          );

          // Same-length edits retain the old offset buffer but not stale rows.
          store.put(
            'folder-7/leaf-2',
            _node('folder-7/leaf-2', 'folder-7', name: 'updated'),
          );
          store.put(
            'file-4.dart',
            _node('file-4.dart', parent, name: 'updated file'),
          );
          current = data();
          final edited = check();
          expect(edited.last, same(last));
          expect(
            (edited as tree.IndexedVisibleRows).indexOfVisibleNode(
              'folder-7/leaf-2',
              current,
            ),
            greaterThan(0),
          );

          // Shift stable retained blocks; a new range and a moved descendant
          // must still use the new layout's exact child slots.
          final removed = ids.removeAt(140);
          store.remove(removed);
          ids.insert(11, 'inserted');
          store.put('inserted', _node('inserted', parent));
          final leaves = List<String>.of(seed['folder-130']!.childIds);
          final moved = leaves.removeLast();
          store.put(
            'folder-130',
            _node('folder-130', parent, children: leaves),
          );
          ids.insert(2700, moved);
          store.put(moved, _node(moved, parent));
          store.put(
            parent,
            _node(parent, nested ? _root : '', children: List.of(ids)),
          );
          current = data();
          final structural = check() as tree.IndexedVisibleRows;
          expect(structural.indexOfVisibleNode(removed, current), -1);
          expect(
            structural.indexOfVisibleNode(moved, current),
            greaterThan(2600),
          );
          expect(initial.map(_fields).toList(), initialFields);

          // Unknown change sets and independently rebuilt layouts must not
          // reuse slots from a different lineage.
          final reordered = List<String>.of(ids)
            ..insert(0, ids.last)
            ..removeLast();
          store.put(
            parent,
            _node(parent, nested ? _root : '', children: reordered),
          );
          current = data();
          strategy.prepareUpdate(current, null);
          check();
          expect(initial.map(_fields).toList(), initialFields);
        },
      );
    }
  }

  test(
    'benchmark wide slot block publication and expansion',
    () {
      for (final shape in ['medium', 'wide', 'nested']) {
        final medium = shape == 'medium';
        final nested = shape == 'nested';
        final seed = medium ? _fixture(2000, 20) : _wideRootFixture(40000);
        final parent = nested ? 'wide' : _root;
        final ids = List<String>.of(seed[_root]!.childIds);
        final folders = <String>[];
        if (medium) {
          folders.addAll(ids);
        } else {
          for (final id in ids) {
            seed[id] = _node(id, parent);
          }
          for (var i = 0; i < 32; i++) {
            final folder = 'folder-$i';
            final leaves = [for (var j = 0; j < 24; j++) '$folder/leaf-$j'];
            folders.add(folder);
            ids.insert((i ~/ 2) * 2400 + i % 2 * 4, folder);
            seed[folder] = _node(folder, parent, children: leaves);
            for (final leaf in leaves) {
              seed[leaf] = _node(leaf, folder);
            }
          }
          seed[parent] = _node(parent, nested ? _root : '', children: ids);
          if (nested) seed[_root] = _node(_root, '', children: [parent]);
        }
        final initialExpanded = {if (nested) parent, ...folders};
        final edits = <tree.TreeNode>[];
        final finalNodes = Map<String, tree.TreeNode>.of(seed);
        for (var i = 0; i < 120; i++) {
          final folder = folders[(i * 127) % folders.length];
          final leaf = seed[folder]!.childIds[i % (medium ? 20 : 24)];
          final edit = seed[leaf]!.copyWith(name: 'slot-edit-$i');
          edits.add(edit);
          finalNodes[leaf] = edit;
        }
        final finalData = _data(Map.unmodifiable(finalNodes));
        final expected = const _ReferenceFlatten().flatten(
          data: finalData,
          expandedIds: initialExpanded,
        );
        ({int cold, int edits, int expansion, int lookup}) run(bool slots) {
          final strategy = WorkspaceExplorerFlattenStrategy(
            slotWideBlocks: slots,
          );
          final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
            ..replace(seed.entries);
          tree.TreeData snapshot() {
            final next = _data(store.snapshot());
            strategy.prepareUpdate(next, store.takeChangedKeys());
            return next;
          }

          final watch = Stopwatch()..start();
          final controller = tree.DirectoryTreeController(
            data: snapshot(),
            flattenStrategy: strategy,
            immutableVisibleRows: true,
            lazyLookupIndexes: true,
          );
          controller.expansions.expandAll(initialExpanded);
          watch.stop();
          final cold = watch.elapsedMicroseconds;
          var editTime = 0;
          var expansionTime = 0;
          try {
            for (var i = 0; i < edits.length; i++) {
              final edit = edits[i];
              final folder = folders[(i * 127) % folders.length];
              watch
                ..reset()
                ..start();
              store.put(edit.id, edit);
              controller.rebuild(snapshot());
              final row =
                  controller.visibleNodes[controller.indexOfNode(edit.id)];
              watch.stop();
              editTime += watch.elapsedMicroseconds;
              expect(row.name, edit.name);
              watch
                ..reset()
                ..start();
              controller.collapse(folder);
              final absent = controller.indexOfNode(edit.id);
              controller.expansions.expandAll([folder]);
              final restored = controller.indexOfNode(edit.id);
              watch.stop();
              expansionTime += watch.elapsedMicroseconds;
              expect(absent, -1);
              expect(restored, greaterThanOrEqualTo(0));
            }
            _expectRows(controller.visibleNodes, expected);
            watch
              ..reset()
              ..start();
            var checksum = 0;
            for (var pass = 0; pass < 2; pass++) {
              for (var i = 0; i < expected.length; i++) {
                final index = (i * 131 + pass) % expected.length;
                checksum += controller.indexOfNode(expected[index].id);
              }
            }
            watch.stop();
            final lookup = watch.elapsedMicroseconds;
            expect(checksum, expected.length * (expected.length - 1));
            for (var i = 0; i < expected.length; i++) {
              expect(controller.indexOfNode(expected[i].id), i);
            }
            return (
              cold: cold,
              edits: editTime,
              expansion: expansionTime,
              lookup: lookup,
            );
          } finally {
            controller.dispose();
          }
        }

        run(false);
        run(true);
        final before = <({int cold, int edits, int expansion, int lookup})>[];
        final after = <({int cold, int edits, int expansion, int lookup})>[];
        for (var i = 0; i < 7; i++) {
          for (final slots in i.isEven ? [false, true] : [true, false]) {
            (slots ? after : before).add(run(slots));
          }
        }
        double median(Iterable<int> values) {
          final sorted = values.toList()..sort();
          return sorted[3] / 1000;
        }

        final oldEdit = median(before.map((s) => s.edits));
        final newEdit = median(after.map((s) => s.edits));
        final oldExpand = median(before.map((s) => s.expansion));
        final newExpand = median(after.map((s) => s.expansion));
        final oldLookup = median(before.map((s) => s.lookup));
        final newLookup = median(after.map((s) => s.lookup));
        // ignore: avoid_print
        print(
          'Wide slot blocks shape=$shape cold=${median(before.map((s) => s.cold))}->${median(after.map((s) => s.cold))} edits=$oldEdit->$newEdit expansion=$oldExpand->$newExpand lookup=$oldLookup->$newLookup',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  for (final nested in [false, true]) {
    test('retained wide blocks validate only dirty slots (nested=$nested)', () {
      final seed = _wideRootFixture(6000);
      final parent = nested ? 'wide' : _root;
      final ids = List<String>.of(seed[_root]!.childIds);
      for (final id in ids) {
        seed[id] = _node(id, parent);
      }
      ids.insert(0, 'folder');
      seed['folder'] = _node('folder', parent, children: ['leaf']);
      seed['leaf'] = _node('leaf', 'folder');
      final countedIds = _CountedChildIds(ids);
      seed[parent] = _node(parent, nested ? _root : '', children: countedIds);
      if (nested) seed[_root] = _node(_root, '', children: [parent]);
      final expanded = {if (nested) parent, 'folder'};
      final next = Map<String, tree.TreeNode>.of(seed)
        ..['leaf'] = _node('leaf', 'folder', name: 'changed leaf')
        ..['file-7.dart'] = _node('file-7.dart', parent, name: 'mixed edit')
        ..['file-3000.dart'] = _node(
          'file-3000.dart',
          parent,
          name: 'compact edit',
        );
      ({int children, int nodes}) run(bool sparse) {
        final strategy = WorkspaceExplorerFlattenStrategy(
          sparseWideBlocks: sparse,
        );
        final beforeData = _data(Map.unmodifiable(seed));
        final before = strategy.flatten(
          data: beforeData,
          expandedIds: expanded,
        );
        final beforeFields = before.map(_fields).toList();
        final stable = before.last;
        final sameBlock = before[nested ? 4 : 3];
        final counted = _CountedRootNodes(Map.unmodifiable(next));
        final data = _data(counted);
        countedIds.reads = 0;
        strategy.prepareUpdate(data, {'leaf', 'file-7.dart', 'file-3000.dart'});
        final after = strategy.flatten(data: data, expandedIds: expanded);
        final result = (children: countedIds.reads, nodes: counted.reads);
        _expectRows(
          after,
          const _ReferenceFlatten().flatten(data: data, expandedIds: expanded),
        );
        expect(after.last, same(stable));
        expect(after[nested ? 4 : 3], same(sameBlock));
        expect(before.map(_fields).toList(), beforeFields);
        final indexed = after as tree.IndexedVisibleRows;
        for (var i = 0; i < after.length; i++) {
          expect(indexed.indexOfVisibleNode(after[i].id, data), i);
        }
        // A hidden descendant update must retain the collapsed row buffer.
        final collapsed = {if (nested) parent};
        final hidden = strategy.flatten(data: data, expandedIds: collapsed);
        final changed = Map<String, tree.TreeNode>.of(next)
          ..['leaf'] = _node('leaf', 'folder', name: 'hidden edit');
        final changedData = _data(Map.unmodifiable(changed));
        strategy.prepareUpdate(changedData, {'leaf'});
        final hiddenAfter = strategy.flatten(
          data: changedData,
          expandedIds: collapsed,
        );
        expect(hiddenAfter, same(hidden));
        final reopened = strategy.flatten(
          data: changedData,
          expandedIds: expanded,
        );
        _expectRows(
          reopened,
          const _ReferenceFlatten().flatten(
            data: changedData,
            expandedIds: expanded,
          ),
        );
        return result;
      }

      final before = run(false);
      final after = run(true);
      expect(before.children, greaterThanOrEqualTo(256));
      expect(after.children, lessThan(before.children ~/ 4));
      expect(after.nodes, lessThan(before.nodes ~/ 4));
      // ignore: avoid_print
      print(
        'Retained block nested=$nested child_reads=${before.children}->${after.children} node_reads=${before.nodes}->${after.nodes}',
      );
    });
  }

  test(
    'benchmark retained mixed block sparse publications',
    () {
      for (final shape in ['medium', 'wide', 'nested']) {
        final medium = shape == 'medium';
        final nested = shape == 'nested';
        final seed = medium ? _fixture(2000, 20) : _wideRootFixture(40000);
        final parent = nested ? 'wide' : _root;
        final ids = List<String>.of(seed[_root]!.childIds);
        final folders = <String>[];
        if (medium) {
          folders.addAll(ids);
        } else {
          for (final id in ids) {
            seed[id] = _node(id, parent);
          }
          for (var i = 0; i < 16; i++) {
            final folder = 'folder-$i';
            final leaves = [for (var j = 0; j < 24; j++) '$folder/leaf-$j'];
            folders.add(folder);
            ids.insert(i * 2400, folder);
            seed[folder] = _node(folder, parent, children: leaves);
            for (final id in leaves) {
              seed[id] = _node(id, folder);
            }
          }
          seed[parent] = _node(parent, nested ? _root : '', children: ids);
          if (nested) seed[_root] = _node(_root, '', children: [parent]);
        }
        final expanded = {if (nested) parent, ...folders};
        final updates = <List<tree.TreeNode>>[];
        final finalNodes = Map<String, tree.TreeNode>.of(seed);
        for (var i = 0; i < 120; i++) {
          final folder = folders[(i * 127) % folders.length];
          final leaf = seed[folder]!.childIds[i % (medium ? 20 : 24)];
          final changes = [
            seed[leaf]!.copyWith(name: 'leaf-update-$i'),
            if (!medium)
              seed['file-${i * 331 % 40000}.dart']!.copyWith(
                name: 'file-update-$i',
              ),
          ];
          updates.add(changes);
          for (final node in changes) {
            finalNodes[node.id] = node;
          }
        }
        final expectedData = _data(Map.unmodifiable(finalNodes));
        final expected = const _ReferenceFlatten().flatten(
          data: expectedData,
          expandedIds: expanded,
        );
        int run(bool sparse) {
          final strategy = WorkspaceExplorerFlattenStrategy(
            sparseWideBlocks: sparse,
          );
          final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
            ..replace(seed.entries);
          tree.TreeData snapshot() {
            final next = _data(store.snapshot());
            strategy.prepareUpdate(next, store.takeChangedKeys());
            return next;
          }

          final controller = tree.DirectoryTreeController(
            data: snapshot(),
            flattenStrategy: strategy,
            immutableVisibleRows: true,
            lazyLookupIndexes: true,
          );
          controller.expansions.expandAll(expanded);
          var elapsed = 0;
          try {
            for (final changes in updates) {
              final watch = Stopwatch()..start();
              for (final node in changes) {
                store.put(node.id, node);
              }
              controller.rebuild(snapshot());
              final row = controller
                  .visibleNodes[controller.indexOfNode(changes.first.id)];
              watch.stop();
              elapsed += watch.elapsedMicroseconds;
              expect(row.name, changes.first.name);
            }
            _expectRows(controller.visibleNodes, expected);
            for (var i = 0; i < expected.length; i++) {
              expect(controller.indexOfNode(expected[i].id), i);
            }
            return elapsed;
          } finally {
            controller.dispose();
          }
        }

        run(false);
        run(true);
        final before = <int>[];
        final after = <int>[];
        for (var i = 0; i < 7; i++) {
          for (final sparse in i.isEven ? [false, true] : [true, false]) {
            (sparse ? after : before).add(run(sparse));
          }
        }
        before.sort();
        after.sort();
        final old = before[3] / 1000;
        final next = after[3] / 1000;
        // ignore: avoid_print
        print(
          'Retained mixed blocks shape=$shape batches=120 before_ms=$old after_ms=$next speedup=${old / next}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  test(
    'medium mixed root only revisits the dirty block and retains old snapshots',
    () {
      final seed = _fixture(640, 20);
      final ids = _CountedChildIds(seed[_root]!.childIds);
      seed[_root] = _node(_root, '', children: ids);
      final expanded = seed[_root]!.childIds.toSet();
      int run(bool medium) {
        final strategy = WorkspaceExplorerFlattenStrategy(
          mediumMixedRoot: medium,
        );
        final firstData = _data(Map.unmodifiable(seed));
        final before = strategy.flatten(data: firstData, expandedIds: expanded);
        final stable = before.last;
        final beforeFields = before.map(_fields).toList();
        const target = 'dir-1/file-10.dart';
        final next = Map<String, tree.TreeNode>.of(seed)
          ..[target] = _node(target, 'dir-1', name: 'changed');
        final data = _data(Map.unmodifiable(next));
        ids.reads = 0;
        strategy.prepareUpdate(data, {target});
        final after = strategy.flatten(data: data, expandedIds: expanded);
        final reads = ids.reads;
        final expected = const _ReferenceFlatten().flatten(
          data: data,
          expandedIds: expanded,
        );
        _expectRows(after, expected);
        expect(after.last, same(stable));
        expect(before.map(_fields).toList(), beforeFields);
        final indexed = after as tree.IndexedVisibleRows;
        for (var i = 0; i < after.length; i++) {
          expect(indexed.indexOfVisibleNode(after[i].id, data), i);
        }
        expect(indexed.indexOfVisibleNode(_root, data), -1);
        return reads;
      }

      final before = run(false);
      final after = run(true);
      expect(before, greaterThanOrEqualTo(640));
      // One 128-child block plus a few validated position reads.
      expect(after, lessThanOrEqualTo(136));
      expect(after, lessThan(before ~/ 4));
      // ignore: avoid_print
      print('Medium mixed root child ID reads: $before -> $after');
    },
  );

  test('medium mixed root handles structural moves, reordering, filter and size transitions', () {
    final seed = _fixture(530, 20);
    final harness = _Harness(seed);
    addTearDown(harness.dispose);
    final ids = List<String>.of(seed[_root]!.childIds);
    harness.expand(ids);
    final initial = harness.controller.visibleNodes;
    final initialFields = initial.map(_fields).toList();
    final stable = initial.last;
    const from = 'dir-1';
    const to = 'dir-129';
    final left = List<String>.of(seed[from]!.childIds);
    final right = List<String>.of(seed[to]!.childIds);
    final moved = left.removeAt(3);
    right.insert(6, moved);
    harness.store.put(moved, _node(moved, to));
    harness.store.put(from, _node(from, _root, children: List.of(left)));
    harness.store.put(to, _node(to, _root, children: List.of(right)));
    harness.select(moved);
    harness.publish();
    expect(harness.controller.visibleNodes.last, same(stable));
    expect(harness.controller.selection.selectedIds, {moved});
    expect(harness.controller.indexOfNode(moved), greaterThan(129 * 20));
    harness.collapse(to);
    expect(harness.controller.indexOfNode(moved), -1);
    harness.expand([to]);
    harness.filter('file-3.dart');
    harness.filter('');
    final reordered = List<String>.of(ids)
      ..insert(0, ids.last)
      ..removeLast();
    harness.store.put(_root, _node(_root, '', children: reordered));
    harness.publish();
    expect(harness.controller.visibleNodes.first.id, ids.last);
    final malformed = List<String>.of(reordered)..insert(4, reordered[4]);
    harness.store.put(_root, _node(_root, '', children: malformed));
    // The reference traversal can expose duplicate IDs for malformed
    // input. Verify the fallback rows without asserting unique indexes.
    harness.data = _data(harness.store.snapshot());
    harness.strategy.prepareUpdate(
      harness.data,
      harness.store.takeChangedKeys(),
    );
    harness.controller.rebuild(harness.data);
    harness.reference.rebuild(harness.data);
    _expectRows(
      harness.controller.visibleNodes,
      harness.reference.visibleNodes,
    );
    harness.store.put(_root, _node(_root, '', children: reordered));
    harness.publish();

    // Drop below the new 512-child threshold, then restore it. Keep
    // removed subtrees detached to isolate the fanout transition.
    final smaller = reordered.take(511).toList();
    harness.store.put(_root, _node(_root, '', children: smaller));
    harness.publish();
    expect(harness.controller.indexOfNode(reordered.last), -1);
    harness.store.put(_root, _node(_root, '', children: reordered));
    harness.publish();
    expect(
      harness.controller.indexOfNode(reordered.last),
      greaterThanOrEqualTo(0),
    );
    expect(initial.map(_fields).toList(), initialFields);
  });

  test(
    'benchmark medium mixed root controller publications',
    () {
      for (final shape in [(512, 80), (2000, 20)]) {
        final (folders, files) = shape;
        final seed = _fixture(folders, files);
        final rootIds = seed[_root]!.childIds;
        final updates =
            <
              ({
                String folder,
                String? removed,
                String id,
                tree.TreeNode node,
                tree.TreeNode? parent,
              })
            >[];
        final working = Map<String, tree.TreeNode>.of(seed);
        for (var i = 0; i < 120; i++) {
          final folder = rootIds[(i * 127) % folders];
          final parent = working[folder]!;
          final old = parent.childIds[i % files];
          if (i % 4 == 3) {
            final inserted = '$folder/renamed-$i.dart';
            final children = List<String>.of(parent.childIds);
            children[i % files] = inserted;
            final nextParent = parent.copyWith(childIds: children);
            final nextNode = _node(inserted, folder);
            updates.add((
              folder: folder,
              removed: old,
              id: inserted,
              node: nextNode,
              parent: nextParent,
            ));
            working.remove(old);
            working[inserted] = nextNode;
            working[folder] = nextParent;
          } else {
            final nextNode = working[old]!.copyWith(name: 'updated-$i');
            updates.add((
              folder: folder,
              removed: null,
              id: old,
              node: nextNode,
              parent: null,
            ));
            working[old] = nextNode;
          }
        }
        final expectedData = _data(Map.unmodifiable(working));
        final expected = const _ReferenceFlatten().flatten(
          data: expectedData,
          expandedIds: rootIds.toSet(),
        );
        ({int cold, int warm}) run(bool medium) {
          final strategy = WorkspaceExplorerFlattenStrategy(
            mediumMixedRoot: medium,
          );
          final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
            ..replace(seed.entries);
          tree.TreeData snapshot() {
            final next = _data(store.snapshot());
            strategy.prepareUpdate(next, store.takeChangedKeys());
            return next;
          }

          final cold = Stopwatch()..start();
          final controller = tree.DirectoryTreeController(
            data: snapshot(),
            flattenStrategy: strategy,
            immutableVisibleRows: true,
            lazyLookupIndexes: true,
          );
          controller.expansions.expandAll(rootIds);
          cold.stop();
          var warm = 0;
          try {
            for (final update in updates) {
              final watch = Stopwatch()..start();
              if (update.removed != null) store.remove(update.removed!);
              store.put(update.id, update.node);
              if (update.parent != null) {
                store.put(update.folder, update.parent!);
              }
              controller.rebuild(snapshot());
              final position = controller.indexOfNode(update.id);
              final row = controller.visibleNodes[position];
              watch.stop();
              warm += watch.elapsedMicroseconds;
              expect(row.id, update.id);
              expect(row.name, update.node.name);
            }
            _expectRows(controller.visibleNodes, expected);
            for (var i = 0; i < expected.length; i++) {
              expect(controller.indexOfNode(expected[i].id), i);
            }
            return (cold: cold.elapsedMicroseconds, warm: warm);
          } finally {
            controller.dispose();
          }
        }

        run(false);
        run(true);
        final before = <({int cold, int warm})>[];
        final after = <({int cold, int warm})>[];
        for (var i = 0; i < 7; i++) {
          for (final medium in i.isEven ? [false, true] : [true, false]) {
            (medium ? after : before).add(run(medium));
          }
        }
        double median(Iterable<int> values) {
          final sorted = values.toList()..sort();
          return sorted[3] / 1000;
        }

        final old = median(before.map((v) => v.warm));
        final next = median(after.map((v) => v.warm));
        // ignore: avoid_print
        print(
          'Medium mixed root folders=$folders files=${folders * files} updates=120 old_ms=$old new_ms=$next speedup=${old / next} cold_old_ms=${median(before.map((v) => v.cold))} cold_new_ms=${median(after.map((v) => v.cold))}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  test(
    'sparse edits reuse unaffected branches and preserve old visible snapshots',
    () {
      final seed = _fixture(6, 60);
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      harness.expand(['dir-0', 'dir-1', 'dir-2']);
      harness.select('dir-0/file-0.dart');
      final before = harness.controller.visibleNodes;
      final oldRow = before.firstWhere((row) => row.id == 'dir-1/file-12.dart');
      final oldFields = before.map(_fields).toList();

      const removed = 'dir-0/file-0.dart';
      const added = 'dir-0/new.dart';
      harness.store.remove(removed);
      harness.store.put(added, _node(added, 'dir-0', name: 'new.dart'));
      harness.store.put(
        'dir-0',
        _node(
          'dir-0',
          _root,
          children: [added, ...seed['dir-0']!.childIds.skip(1)],
        ),
      );
      harness.publish();
      expect(harness.controller.selection.selectedIds, isEmpty);
      expect(harness.controller.indexOfNode(removed), -1);
      expect(harness.controller.indexOfNode(added), greaterThanOrEqualTo(0));
      expect(
        harness.controller.visibleNodes.firstWhere(
          (row) => row.id == oldRow.id,
        ),
        same(oldRow),
      );
      expect(before.map(_fields).toList(), oldFields);

      final visible = harness.controller.visibleNodes;
      const hidden = 'dir-5/file-1.dart';
      harness.store.put(hidden, _node(hidden, 'dir-5', name: 'changed hidden'));
      harness.publish();
      expect(harness.controller.visibleNodes, same(visible));
      harness.expand(['dir-5']);
      expect(
        harness.controller.visibleNodes
            .firstWhere((row) => row.id == hidden)
            .name,
        'changed hidden',
      );
      harness.collapse('dir-5');
      expect(harness.controller.indexOfNode(hidden), -1);
    },
  );

  test('root reordering, cross-branch move, placeholder and filter fallback retain exact rows', () {
    final seed = _fixture(6, 60);
    const folder = 'dir-0/lazy';
    const placeholder = '${_placeholder}dir-0/lazy';
    seed['dir-0'] = _node(
      'dir-0',
      _root,
      children: [...seed['dir-0']!.childIds, folder],
    );
    seed[folder] = _node(folder, 'dir-0', children: [placeholder]);
    seed[placeholder] = _node(placeholder, folder);
    final harness = _Harness(seed);
    addTearDown(harness.dispose);
    harness.expand(['dir-0', 'dir-1', folder]);
    expect(
      harness.controller.visibleNodes.any((row) => row.id == placeholder),
      isFalse,
    );
    expect(
      harness.controller.visibleNodes
          .firstWhere((row) => row.id == folder)
          .hasChildren,
      isTrue,
    );
    final prior = harness.controller.visibleNodes;
    final stable = prior.firstWhere((row) => row.id == 'dir-1/file-3.dart');
    harness.store.put(
      _root,
      _node(_root, '', children: seed[_root]!.childIds.reversed.toList()),
    );
    harness.publish();
    expect(harness.controller.visibleNodes.first.id, 'dir-5');
    expect(
      harness.controller.visibleNodes.firstWhere((row) => row.id == stable.id),
      same(stable),
    );

    // Move an existing ID between parents. Both old and new branches must
    // be invalidated, including a changed depth.
    const moved = 'dir-1/file-0.dart';
    harness.store.put(
      'dir-1',
      _node('dir-1', _root, children: seed['dir-1']!.childIds.skip(1).toList()),
    );
    harness.store.remove(placeholder);
    harness.store.put(folder, _node(folder, 'dir-0', children: [moved]));
    harness.store.put(
      moved,
      _node(
        moved,
        folder,
        name: 'moved.dart',
        virtualPath: '/dir-0/lazy/moved.dart',
      ),
    );
    harness.publish();
    expect(
      harness.controller.visibleNodes
          .firstWhere((row) => row.id == moved)
          .depth,
      2,
    );
    expect(
      harness.controller.visibleNodes.firstWhere((row) => row.id == moved).name,
      'moved.dart',
    );
    harness.filter('moved');
    harness.filter('');
    harness.collapse('dir-0');
    harness.expand(['dir-0']);

    // Full replacements have no incremental change set.
    harness.store.replace(seed.entries);
    harness.publish();
    expect(harness.controller.visibleNodes.first.id, 'dir-0');
    expect(
      harness.controller.visibleNodes
          .firstWhere((row) => row.id == moved)
          .depth,
      1,
    );
  });

  test('unknown change sets, very wide roots and inconsistent parent links use reference traversal', () {
    final seed = _fixture(6, 60);
    final strategy = WorkspaceExplorerFlattenStrategy();
    final expanded = {'dir-0', 'dir-1'};
    final initial = _data(Map.unmodifiable(seed));
    final before = strategy.flatten(data: initial, expandedIds: expanded);
    final changed = Map<String, tree.TreeNode>.of(seed)
      ..['dir-0/file-0.dart'] = _node(
        'dir-0/file-0.dart',
        'dir-0',
        name: 'updated',
      );
    final next = _data(Map.unmodifiable(changed));
    final actual = strategy.flatten(data: next, expandedIds: expanded);
    _expectRows(
      actual,
      const _ReferenceFlatten().flatten(data: next, expandedIds: expanded),
    );
    expect(
      actual.firstWhere((row) => row.id == 'dir-0/file-0.dart').name,
      'updated',
    );
    expect(
      actual.firstWhere((row) => row.id == 'dir-1/file-0.dart'),
      isNot(same(before.firstWhere((row) => row.id == 'dir-1/file-0.dart'))),
    );

    changed['dir-0/file-0.dart'] = _node(
      'dir-0/file-0.dart',
      'dir-1',
      name: 'ambiguous',
    );
    final ambiguous = _data(Map.unmodifiable(changed));
    strategy.prepareUpdate(ambiguous, {'dir-0/file-0.dart'});
    _expectRows(
      strategy.flatten(data: ambiguous, expandedIds: expanded),
      const _ReferenceFlatten().flatten(data: ambiguous, expandedIds: expanded),
    );

    final wide = _data(Map.unmodifiable(_fixture(2050, 0)));
    _expectRows(
      strategy.flatten(data: wide, expandedIds: expanded),
      const _ReferenceFlatten().flatten(data: wide, expandedIds: expanded),
    );
  });

  test(
    'snapshot handoff tracks compaction, repeated edits and full invalidation',
    () {
      final store = WorkspaceExplorerNodeSnapshots<int>()
        ..replace({for (var i = 0; i < 1000; i++) '$i': i}.entries);
      expect(store.takeChangedKeys(), isNull);
      store.put('10', 2);
      store.put('10', 3);
      store.remove('11');
      store.put('new', 1);
      store.remove('missing');
      store.snapshot();
      expect(store.takeChangedKeys(), {'10', '11', 'new'});
      expect(store.takeChangedKeys(), isEmpty);
      for (var i = 0; i < 300; i++) {
        store.put('added-$i', i);
      }
      store.snapshot(); // Overlay compacts, but all changed keys are retained.
      expect(store.takeChangedKeys(), {
        for (var i = 0; i < 300; i++) 'added-$i',
      });
      for (var i = 0; i < 513; i++) {
        store.put('bulk-$i', i);
      }
      expect(store.takeChangedKeys(), isNull);
      store.clear();
      expect(store.takeChangedKeys(), isNull);
    },
  );

  test('segmented rows preserve ordering, range selection, old snapshots and branch offsets', () {
    final seed = _fixture(16, 200);
    final harness = _Harness(seed);
    addTearDown(harness.dispose);
    final dirs = seed[_root]!.childIds;
    harness.expand(dirs);
    final rows = harness.controller.visibleNodes;
    expect(rows, isA<tree.IndexedVisibleRows>());
    expect(rows.length, 3216);
    final before = rows.map(_fields).toList();
    for (final (start, end) in [
      (0, 0),
      (0, 1),
      (199, 205),
      (200, 402),
      (3210, 3216),
      (3216, 3216),
    ]) {
      expect(
        rows.getRange(start, end).map(_fields).toList(),
        before.sublist(start, end),
      );
    }
    expect(rows.toList().map(_fields).toList(), before);
    expect(() => rows[-1], throwsRangeError);
    expect(() => rows[rows.length], throwsRangeError);
    expect(() => rows.getRange(-1, 1), throwsRangeError);
    expect(() => rows.getRange(0, rows.length + 1), throwsRangeError);
    expect(() => rows.add(rows.first), throwsUnsupportedError);
    expect(() => rows[0] = rows.last, throwsUnsupportedError);
    expect(rows.clear, throwsUnsupportedError);
    expect(harness.controller.indexOfNode(_root), -1);
    expect(harness.controller.indexOfNode('missing'), -1);

    const anchor = 'dir-0/file-198.dart';
    const end = 'dir-2/file-3.dart';
    harness.controller.selectRange(anchorId: anchor, toId: end);
    harness.reference.selectRange(anchorId: anchor, toId: end);
    harness.check();
    expect(
      harness.controller.selection.selectedIds,
      containsAll([anchor, end, 'dir-1']),
    );

    // Change the length of the first branch. All later branch-local
    // indexes stay valid while global offsets move forward.
    final stableRow = rows[201];
    final stableIndex = harness.controller.indexOfNode(stableRow.id);
    const added = 'dir-0/added.dart';
    harness.store.put(added, _node(added, 'dir-0'));
    harness.store.put(
      'dir-0',
      seed['dir-0']!.copyWith(childIds: [added, ...seed['dir-0']!.childIds]),
    );
    harness.publish();
    expect(harness.controller.visibleNodes, isA<tree.IndexedVisibleRows>());
    expect(harness.controller.indexOfNode(stableRow.id), stableIndex + 1);
    expect(harness.controller.visibleNodes[stableIndex + 1], same(stableRow));
    expect(rows.map(_fields).toList(), before);

    harness.store.put(
      _root,
      seed[_root]!.copyWith(childIds: dirs.reversed.toList()),
    );
    harness.publish();
    expect(harness.controller.visibleNodes.first.id, dirs.last);
    expect(harness.controller.indexOfNode(stableRow.id), 14 * 201);
    expect(harness.controller.visibleNodes[14 * 201], same(stableRow));

    // Drop below the segmented threshold and restore it. Hidden or
    // removed IDs must not be returned by either indexing representation.
    for (final id in dirs.take(7)) {
      harness.collapse(id);
    }
    expect(
      harness.controller.visibleNodes,
      isNot(isA<tree.IndexedVisibleRows>()),
    );
    expect(harness.controller.indexOfNode(anchor), -1);
    harness.expand(dirs);
    expect(harness.controller.visibleNodes, isA<tree.IndexedVisibleRows>());
    expect(harness.controller.indexOfNode(anchor), greaterThanOrEqualTo(0));
    harness.filter('file-199.dart');
    expect(
      harness.controller.visibleNodes,
      isNot(isA<tree.IndexedVisibleRows>()),
    );
    harness.filter('');
    expect(harness.controller.visibleNodes, isA<tree.IndexedVisibleRows>());
    expect(rows.map(_fields).toList(), before);
  });

  test(
    'segmented list lookup follows moved nodes and current hidden graph',
    () {
      final seed = _fixture(16, 200);
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      final dirs = seed[_root]!.childIds;
      harness.expand(dirs.take(15));
      final before = harness.controller.visibleNodes;
      expect(before, isA<tree.IndexedVisibleRows>());
      const hidden = 'dir-15/file-2.dart';
      expect(harness.controller.indexOfNode(hidden), -1);
      harness.store.put(hidden, _node(hidden, 'dir-15', name: 'hidden update'));
      harness.publish();
      expect(harness.controller.visibleNodes, same(before));
      expect(harness.controller.indexOfNode(hidden), -1);

      // A node ID moves from a hidden to an expanded branch, then vanishes.
      harness.store.put(
        'dir-15',
        seed['dir-15']!.copyWith(
          childIds: [
            for (final id in seed['dir-15']!.childIds)
              if (id != hidden) id,
          ],
        ),
      );
      harness.store.put(hidden, _node(hidden, 'dir-0'));
      harness.store.put(
        'dir-0',
        seed['dir-0']!.copyWith(childIds: [hidden, ...seed['dir-0']!.childIds]),
      );
      harness.publish();
      expect(harness.controller.indexOfNode(hidden), 1);
      harness.controller.selectRange(
        anchorId: hidden,
        toId: 'dir-1/file-0.dart',
      );
      harness.reference.selectRange(
        anchorId: hidden,
        toId: 'dir-1/file-0.dart',
      );
      harness.check();
      harness.store.remove(hidden);
      harness.store.put('dir-0', seed['dir-0']!);
      harness.publish();
      expect(harness.controller.indexOfNode(hidden), -1);
      expect(harness.controller.selection.selectedIds, isNot(contains(hidden)));
    },
  );

  testWidgets(
    'segmented visible rows keep scroll anchor and selection across branch insert and removal',
    (tester) async {
      final seed = _fixture(16, 200);
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      harness.expand(seed[_root]!.childIds);
      final controller = harness.controller;
      expect(controller.visibleNodes, isA<tree.IndexedVisibleRows>());
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      await tester.pumpWidget(
        MaterialApp(
          home: SizedBox(
            height: 240,
            child: tree.DirectoryTreeView(
              controller: controller,
              scrollController: scroll,
              showScrollbar: false,
              nodeBuilder: (context, node, state) => Text(
                node.name,
                key: ValueKey("text:${node.id}"),
                style: TextStyle(
                  color: state.isSelected ? Colors.red : Colors.black,
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final rowHeight = tree.DirectoryTreeTheme.of(
        tester.element(find.byType(tree.DirectoryTreeView)),
      ).rowHeight;
      const anchor = 'dir-3/file-12.dart';
      final oldIndex = controller.indexOfNode(anchor);
      final offset = oldIndex * rowHeight + 2;
      scroll.jumpTo(offset);
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey("text:$anchor")), findsOneWidget);

      const added = 'dir-0/inserted';
      harness.store.put(added, _node(added, 'dir-0'));
      harness.store.put(
        'dir-0',
        seed['dir-0']!.copyWith(childIds: [added, ...seed['dir-0']!.childIds]),
      );
      harness.publish();
      await tester.pumpAndSettle();
      expect(controller.indexOfNode(anchor), oldIndex + 1);
      expect(scroll.offset, closeTo(offset + rowHeight, 0.01));
      expect(find.byKey(const ValueKey("text:$anchor")), findsOneWidget);

      controller.selectOnly(anchor);
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<Text>(find.byKey(const ValueKey("text:$anchor")))
            .style!
            .color,
        Colors.red,
      );
      expect(scroll.offset, closeTo(offset + rowHeight, 0.01));

      harness.reference.selectOnly(anchor);
      harness.store.remove(added);
      harness.store.put('dir-0', seed['dir-0']!);
      harness.publish();
      await tester.pumpAndSettle();
      expect(controller.indexOfNode(anchor), oldIndex);
      expect(scroll.offset, closeTo(offset, 0.01));
      expect(
        tester
            .widget<Text>(find.byKey(const ValueKey("text:$anchor")))
            .style!
            .color,
        Colors.red,
      );
      expect(tester.takeException(), isNull);
    },
  );
  test(
    'nested single-root segments retain sibling rows and exact deep offsets',
    () {
      final seed = _nestedFixture(16, 200);
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      final dirs = seed['inner']!.childIds;
      harness.expand(['outer', 'inner', ...dirs]);
      final controller = harness.controller;
      final initial = controller.visibleNodes;
      expect(initial, isA<tree.IndexedVisibleRows>());
      expect(initial.length, 3218);
      expect(controller.indexOfNode('outer'), 0);
      expect(controller.indexOfNode('inner'), 1);
      expect(controller.indexOfNode('dir-0'), 2);
      expect(controller.indexOfNode('dir-0/file-0.dart'), 3);
      expect(initial[3].depth, 3);
      final previous = initial.map(_fields).toList();
      const stableId = 'dir-9/file-123.dart';
      final stableIndex = controller.indexOfNode(stableId);
      final stable = initial[stableIndex];

      const added = 'dir-0/added.dart';
      harness.store.put(added, _node(added, 'dir-0'));
      harness.store.put(
        'dir-0',
        seed['dir-0']!.copyWith(childIds: [added, ...seed['dir-0']!.childIds]),
      );
      harness.publish();
      expect(controller.indexOfNode(stableId), stableIndex + 1);
      expect(controller.visibleNodes[stableIndex + 1], same(stable));
      expect(initial.map(_fields).toList(), previous);

      harness.store.put(
        'inner',
        seed['inner']!.copyWith(childIds: dirs.reversed.toList()),
      );
      harness.publish();
      expect(controller.visibleNodes[2].id, dirs.last);
      expect(
        controller.visibleNodes[controller.indexOfNode(stableId)],
        same(stable),
      );
      controller.selectRange(
        anchorId: 'dir-9/file-120.dart',
        toId: 'dir-8/file-2.dart',
      );
      harness.reference.selectRange(
        anchorId: 'dir-9/file-120.dart',
        toId: 'dir-8/file-2.dart',
      );
      harness.check();

      harness.collapse('dir-0');
      final collapsed = controller.visibleNodes;
      harness.store.put(
        added,
        _node(added, 'dir-0', name: 'changed while collapsed'),
      );
      harness.publish();
      expect(controller.indexOfNode(added), -1);
      expect(
        controller.visibleNodes[controller.indexOfNode(stableId)],
        same(stable),
      );
      // The collapsed child's header remains identical.
      expect(
        controller.visibleNodes[controller.indexOfNode('dir-0')],
        same(collapsed.firstWhere((row) => row.id == 'dir-0')),
      );
      harness.expand(['dir-0']);
      expect(
        controller.visibleNodes[controller.indexOfNode(added)].name,
        'changed while collapsed',
      );

      // Move a loaded folder to a different depth. Its old branch must not
      // be reused with stale depth or indexes, and other descendants stay.
      harness.store.put(
        'inner',
        seed['inner']!.copyWith(
          childIds: [
            for (final id in dirs.reversed)
              if (id != 'dir-0') id,
          ],
        ),
      );
      harness.store.put(
        'outer',
        seed['outer']!.copyWith(childIds: ['inner', 'dir-0']),
      );
      harness.store.put(
        'dir-0',
        _node('dir-0', 'outer', children: [added, ...seed['dir-0']!.childIds]),
      );
      harness.publish();
      expect(controller.visibleNodes[controller.indexOfNode(added)].depth, 2);
      expect(
        controller.visibleNodes[controller.indexOfNode(stableId)],
        same(stable),
      );
      harness.collapse('outer');
      expect(controller.visibleNodes.length, 1);
      harness.expand(['outer']);
      expect(controller.visibleNodes[controller.indexOfNode(added)].depth, 2);
      harness.filter('changed while collapsed');
      harness.filter('');
      expect(initial.map(_fields).toList(), previous);
    },
  );

  test('wide direct-file overlays retain rows, indexes and old snapshots', () {
    final seed = _fixture(1, 2600);
    final harness = _Harness(seed);
    addTearDown(harness.dispose);
    const dir = 'dir-0';
    harness.expand([dir]);
    final controller = harness.controller;
    final before = controller.visibleNodes;
    expect(before, isA<tree.IndexedVisibleRows>());
    final oldFields = before.map(_fields).toList();
    final stable = before[2500];
    var children = List<String>.of(seed[dir]!.childIds);

    void replaceAt(int i, String id) {
      harness.store.remove(children[i]);
      children[i] = id;
      harness.store.put(id, _node(id, dir));
      harness.store.put(dir, seed[dir]!.copyWith(childIds: List.of(children)));
    }

    const removed = 'dir-0/file-10.dart';
    const added = 'dir-0/replacement.dart';
    replaceAt(10, added);
    harness.publish();
    final patched = controller.visibleNodes;
    expect(controller.indexOfNode(removed), -1);
    expect(controller.indexOfNode(added), 11);
    expect(patched[2500], same(stable));
    expect(before.map(_fields).toList(), oldFields);
    harness.store.put(added, _node(added, dir, name: 'renamed same id'));
    harness.publish();
    expect(controller.visibleNodes[11].name, 'renamed same id');
    expect(patched[11].name, added);
    // Reintroduce a removed base ID at another edited position.
    replaceAt(20, removed);
    harness.publish();
    expect(controller.indexOfNode(removed), 21);
    expect(controller.indexOfNode(added), 11);
    expect(controller.visibleNodes[2500], same(stable));
    expect(before[11].id, removed);

    // Retained-ID reorders of a positional overlay use complete traversal.
    final reordered = List<String>.of(children);
    final first = reordered[0];
    reordered[0] = reordered[1];
    reordered[1] = first;
    children = reordered;
    harness.store.put(dir, seed[dir]!.copyWith(childIds: List.of(children)));
    harness.publish();
    expect(controller.visibleNodes[1].id, reordered.first);
    expect(controller.visibleNodes[2500], isNot(same(stable)));
    final rebuilt = controller.visibleNodes[2500];
    replaceAt(30, 'dir-0/after-reorder.dart');
    harness.publish();
    expect(controller.visibleNodes[2500], same(rebuilt));
    const extra = 'dir-0/extra.dart';
    children.add(extra);
    harness.store.put(extra, _node(extra, dir));
    harness.store.put(dir, seed[dir]!.copyWith(childIds: List.of(children)));
    harness.publish();
    expect(controller.indexOfNode(extra), children.length);
    expect(controller.visibleNodes.length, 2602);
    harness.collapse(dir);
    expect(controller.indexOfNode(extra), -1);
    harness.expand([dir]);
    expect(controller.indexOfNode(extra), children.length);
    expect(before.map(_fields).toList(), oldFields);
  });

  test('wide overlay compacts after the bounded accumulated replacements', () {
    final seed = _fixture(1, 2200);
    final harness = _Harness(seed);
    addTearDown(harness.dispose);
    const dir = 'dir-0';
    harness.expand([dir]);
    final controller = harness.controller;
    final initial = controller.visibleNodes;
    final stable = initial.last;
    final originalFields = initial.map(_fields).toList();
    final children = List<String>.of(seed[dir]!.childIds);
    // Each publication touches 31 file slots plus the folder header.
    for (var batch = 0; batch < 17; batch++) {
      for (var j = 0; j < 31; j++) {
        final index = batch * 31 + j;
        harness.store.remove(children[index]);
        final id = '$dir/replaced-$index.dart';
        children[index] = id;
        harness.store.put(id, _node(id, dir));
      }
      harness.store.put(dir, seed[dir]!.copyWith(childIds: List.of(children)));
      harness.publish();
      if (batch < 16) {
        expect(controller.visibleNodes.last, same(stable));
      } else {
        // 527 distinct file slots exceed the 512-row overlay limit.
        expect(controller.visibleNodes.last, isNot(same(stable)));
      }
    }
    expect(initial.map(_fields).toList(), originalFields);
    expect(controller.indexOfNode('dir-0/replaced-526.dart'), 527);
    expect(controller.indexOfNode('dir-0/file-526.dart'), -1);
  });

  test(
    'wide file splices preserve identities, indexes and simultaneous row edits',
    () {
      final seed = _fixture(1, 2600);
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      const dir = 'dir-0';
      harness.expand([dir]);
      final controller = harness.controller;
      final initial = controller.visibleNodes;
      final originalFields = initial.map(_fields).toList();
      final children = List<String>.of(seed[dir]!.childIds);
      final stable = initial[2500];
      void publishChildren() {
        harness.store.put(
          dir,
          seed[dir]!.copyWith(childIds: List.of(children)),
        );
        harness.publish();
      }

      // Begin with a nonempty Phase 44 positional overlay as the splice base.
      final firstRemoved = children[10];
      const firstReplacement = 'dir-0/replacement';
      harness.store.remove(firstRemoved);
      children[10] = firstReplacement;
      harness.store.put(firstReplacement, _node(firstReplacement, dir));
      publishChildren();
      final overlay = controller.visibleNodes;
      expect(overlay[2500], same(stable));

      const inserted = 'dir-0/inserted';
      children.insert(0, inserted);
      harness.store.put(inserted, _node(inserted, dir));
      const changed = 'dir-0/file-1000.dart';
      harness.store.put(
        changed,
        _node(changed, dir, name: 'changed in suffix'),
      );
      publishChildren();
      final spliced = controller.visibleNodes;
      expect(controller.indexOfNode(inserted), 1);
      expect(controller.indexOfNode(firstRemoved), -1);
      expect(controller.indexOfNode(firstReplacement), 12);
      expect(controller.indexOfNode(changed), 1002);
      expect(spliced[1002].name, 'changed in suffix');
      expect(spliced[2501], same(stable));
      expect(overlay[1001].name, changed);
      expect(overlay.length, 2601);

      // Remove a base slot and reinsert an ID retired by the frozen overlay.
      final removed = children.removeAt(101);
      harness.store.remove(removed);
      publishChildren();
      expect(controller.indexOfNode(removed), -1);
      expect(controller.visibleNodes[2500], same(stable));
      children.insert(101, firstRemoved);
      harness.store.put(
        firstRemoved,
        _node(firstRemoved, dir, name: 'reintroduced'),
      );
      publishChildren();
      expect(controller.indexOfNode(firstRemoved), 102);
      expect(controller.visibleNodes[102].name, 'reintroduced');
      expect(controller.visibleNodes[2501], same(stable));

      // Replace a small range that spans multiple prior pieces.
      final retired = children.sublist(0, 14);
      children.removeRange(0, 14);
      for (final id in retired) {
        harness.store.remove(id);
      }
      const newFirst = 'dir-0/new-first';
      children.insert(0, newFirst);
      harness.store.put(newFirst, _node(newFirst, dir));
      publishChildren();
      expect(controller.indexOfNode(newFirst), 1);
      expect(controller.indexOfNode(firstReplacement), -1);
      expect(
        controller.visibleNodes[controller.indexOfNode(stable.id)],
        same(stable),
      );
      expect(initial.map(_fields).toList(), originalFields);
      expect(spliced[1002].name, 'changed in suffix');
      expect(spliced[1].id, inserted);

      final rows = controller.visibleNodes;
      final expected = rows.map(_fields).toList();
      expect(
        rows.getRange(0, 115).map(_fields).toList(),
        expected.sublist(0, 115),
      );
      expect(
        rows.getRange(rows.length - 3, rows.length).map(_fields).toList(),
        expected.sublist(rows.length - 3),
      );
      expect(() => rows[-1], throwsRangeError);
      expect(() => rows[rows.length], throwsRangeError);
      expect(() => rows.getRange(0, rows.length + 1), throwsRangeError);
      expect(() => rows.add(stable), throwsUnsupportedError);

      controller.selectRange(anchorId: newFirst, toId: firstRemoved);
      harness.reference.selectRange(anchorId: newFirst, toId: firstRemoved);
      harness.check();

      // An insertion of a folder is not a direct-file splice.
      const folder = 'dir-0/lazy';
      const placeholder = '${_placeholder}dir-0/lazy';
      children.insert(0, folder);
      harness.store.put(folder, _node(folder, dir, children: [placeholder]));
      harness.store.put(placeholder, _node(placeholder, folder));
      publishChildren();
      expect(controller.visibleNodes[1].id, folder);
      expect(controller.visibleNodes[1].hasChildren, isTrue);
      expect(controller.indexOfNode(placeholder), -1);
      expect(
        controller.visibleNodes[controller.indexOfNode(stable.id)],
        isNot(same(stable)),
      );
      harness.collapse(dir);
      harness.expand([dir]);
      harness.check();
    },
  );

  test('wide splice compaction bounds inserted and discarded base rows', () {
    for (final adding in [true, false]) {
      final seed = _fixture(1, 2800);
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      const dir = 'dir-0';
      harness.expand([dir]);
      final controller = harness.controller;
      final original = controller.visibleNodes;
      final originalFields = original.map(_fields).toList();
      final stable = original[1500];
      final children = List<String>.of(seed[dir]!.childIds);
      for (var batch = 0; batch < 16; batch++) {
        if (adding) {
          for (var i = 0; i < 32; i++) {
            final id = '$dir/insert-${batch * 32 + i}';
            children.add(id);
            harness.store.put(id, _node(id, dir));
          }
        } else {
          for (var i = 0; i < 32; i++) {
            harness.store.remove(children.removeLast());
          }
        }
        harness.store.put(
          dir,
          seed[dir]!.copyWith(childIds: List.of(children)),
        );
        harness.publish();
        // At 512 inserted or removed slots plus a replaced header, the
        // bounded piece storage must start a fresh validated compact base.
        final current =
            controller.visibleNodes[controller.indexOfNode(stable.id)];
        if (batch < 15) {
          expect(current, same(stable));
        } else {
          expect(current, isNot(same(stable)));
        }
      }
      expect(original.map(_fields).toList(), originalFields);
    }
  });

  testWidgets(
    'wide splice keeps scroll anchor and selected row after length changes',
    (tester) async {
      final seed = _fixture(1, 2600);
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      const dir = 'dir-0';
      harness.expand([dir]);
      final controller = harness.controller;
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      await tester.pumpWidget(
        MaterialApp(
          home: SizedBox(
            height: 240,
            child: tree.DirectoryTreeView(
              controller: controller,
              scrollController: scroll,
              showScrollbar: false,
              nodeBuilder: (context, node, state) => Text(
                node.name,
                key: ValueKey('text:${node.id}'),
                style: TextStyle(
                  color: state.isSelected ? Colors.red : Colors.black,
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final rowHeight = tree.DirectoryTreeTheme.of(
        tester.element(find.byType(tree.DirectoryTreeView)),
      ).rowHeight;
      const anchor = 'dir-0/file-1200.dart';
      final oldIndex = controller.indexOfNode(anchor);
      final offset = oldIndex * rowHeight + 2;
      scroll.jumpTo(offset);
      await tester.pumpAndSettle();
      harness.select(anchor);
      await tester.pumpAndSettle();
      final finder = find.byKey(const ValueKey('text:$anchor'));
      expect(tester.widget<Text>(finder).style!.color, Colors.red);
      const added = 'dir-0/before-anchor';
      harness.store.put(added, _node(added, dir));
      harness.store.put(
        dir,
        seed[dir]!.copyWith(childIds: [added, ...seed[dir]!.childIds]),
      );
      harness.publish();
      await tester.pumpAndSettle();
      expect(controller.indexOfNode(anchor), oldIndex + 1);
      expect(scroll.offset, closeTo(offset + rowHeight, 0.01));
      expect(tester.widget<Text>(finder).style!.color, Colors.red);
      harness.store.remove(added);
      harness.store.put(dir, seed[dir]!);
      harness.publish();
      await tester.pumpAndSettle();
      expect(controller.indexOfNode(anchor), oldIndex);
      expect(scroll.offset, closeTo(offset, 0.01));
      expect(tester.widget<Text>(finder).style!.color, Colors.red);
      expect(tester.takeException(), isNull);
    },
  );

  test('separated equal-length and growing edits reuse intervening rows', () {
    final seed = _fixture(1, 2800);
    final harness = _Harness(seed);
    addTearDown(harness.dispose);
    const dir = 'dir-0';
    harness.expand([dir]);
    final controller = harness.controller;
    final initial = controller.visibleNodes;
    final initialFields = initial.map(_fields).toList();
    final children = List<String>.of(seed[dir]!.childIds);
    final stable = initial[1200];
    final tail = initial.last;
    void insert(int index, String id) {
      children.insert(index, id);
      harness.store.put(id, _node(id, dir));
    }

    String remove(int index) {
      final id = children.removeAt(index);
      harness.store.remove(id);
      return id;
    }

    void publish() {
      harness.store.put(dir, seed[dir]!.copyWith(childIds: List.of(children)));
      harness.publish();
    }

    // This batch has zero net length change, but shifts a long retained
    // run. The old positional-only path would rebuild the entire folder.
    const inserted = 'dir-0/inserted';
    insert(100, inserted);
    final boundary = children[101];
    harness.store.put(
      boundary,
      _node(boundary, dir, name: 'edited at insertion boundary'),
    );
    final removed = remove(2200);
    harness.select(removed);
    publish();
    final first = controller.visibleNodes;
    final firstFields = first.map(_fields).toList();
    expect(first.length, initial.length);
    expect(controller.indexOfNode(inserted), 101);
    expect(controller.indexOfNode(removed), -1);
    expect(controller.selection.selectedIds, isEmpty);
    expect(controller.indexOfNode(boundary), 102);
    expect(first[102].name, 'edited at insertion boundary');
    expect(first[1201], same(stable));
    expect(first.last, same(tail));

    // Multiple regions of different lengths, plus a same-ID edit and
    // reintroduction of an ID retired by the previous piece snapshot.
    final retired = remove(20);
    insert(400, removed);
    const second = 'dir-0/second';
    const third = 'dir-0/third';
    insert(1700, second);
    insert(2500, third);
    final edited = children[1000];
    harness.store.put(edited, _node(edited, dir, name: 'updated retained row'));
    publish();
    expect(controller.visibleNodes.length, initial.length + 2);
    expect(controller.indexOfNode(retired), -1);
    expect(controller.indexOfNode(removed), 401);
    expect(controller.indexOfNode(second), 1701);
    expect(controller.indexOfNode(third), 2501);
    expect(controller.visibleNodes[1001].name, 'updated retained row');
    expect(
      controller.visibleNodes[controller.indexOfNode(stable.id)],
      same(stable),
    );
    expect(controller.visibleNodes.last, same(tail));
    expect(initial.map(_fields).toList(), initialFields);
    expect(first.map(_fields).toList(), firstFields);

    controller.selectRange(anchorId: removed, toId: second);
    harness.reference.selectRange(anchorId: removed, toId: second);
    harness.check();
    expect(
      controller.selection.selectedIds,
      containsAll([removed, second, stable.id]),
    );
    final rows = controller.visibleNodes;
    final fields = rows.map(_fields).toList();
    expect(
      rows.getRange(390, 420).map(_fields).toList(),
      fields.sublist(390, 420),
    );
    expect(
      rows.getRange(1695, 1710).map(_fields).toList(),
      fields.sublist(1695, 1710),
    );
  });

  test('repeated separated edits preserve ordering and rebuild on wide reorder or budget overflow', () {
    final seed = _fixture(1, 3200);
    final harness = _Harness(seed);
    addTearDown(harness.dispose);
    const dir = 'dir-0';
    harness.expand([dir]);
    final controller = harness.controller;
    final original = controller.visibleNodes;
    final originalFields = original.map(_fields).toList();
    final stable = original.last;
    final children = List<String>.of(seed[dir]!.childIds);
    final retainedSnapshots = <(List<tree.VisibleNode>, List<Object>)>[];
    void publish() {
      harness.store.put(dir, seed[dir]!.copyWith(childIds: List.of(children)));
      harness.publish();
    }

    for (var batch = 0; batch < 20; batch++) {
      if (batch % 5 == 0) {
        final rows = controller.visibleNodes;
        retainedSnapshots.add((rows, rows.map(_fields).toList()));
      }
      final first = '$dir/new-a-$batch';
      final second = '$dir/new-b-$batch';
      final a = 50 + (batch * 31) % 500;
      final b = 1600 + (batch * 47) % 400;
      final oldA = children.removeAt(900 + batch);
      final oldB = children.removeAt(2600 + batch);
      harness.store.remove(oldA);
      harness.store.remove(oldB);
      children.insert(a, first);
      children.insert(b, second);
      harness.store.put(first, _node(first, dir));
      harness.store.put(second, _node(second, dir));
      if (batch.isOdd) {
        final extra = '$dir/extra-$batch';
        children.insert(2300, extra);
        harness.store.put(extra, _node(extra, dir));
      }
      final metadata = children[1400 + batch];
      harness.store.put(metadata, _node(metadata, dir, name: 'batch-$batch'));
      publish();
      expect(controller.indexOfNode(oldA), -1);
      expect(controller.indexOfNode(oldB), -1);
      expect(controller.indexOfNode(first), a + 1);
      expect(controller.indexOfNode(second), b + 1);
      expect(
        controller.visibleNodes[controller.indexOfNode(metadata)].name,
        'batch-$batch',
      );
      expect(controller.visibleNodes.last, same(stable));
    }
    for (final (rows, fields) in retainedSnapshots) {
      expect(rows.map(_fields).toList(), fields);
    }
    expect(original.map(_fields).toList(), originalFields);

    // A retained-ID move across a large range cannot be proved an ordered
    // sparse edit. The reference traversal must rebuild the branch.
    final moved = children.removeAt(20);
    children.insert(2800, moved);
    publish();
    final afterMove = controller.visibleNodes.last;
    expect(controller.indexOfNode(moved), 2801);
    expect(afterMove, isNot(same(stable)));

    // More than 64 changed rows, even spread over small intervals, must
    // not bypass the per-publication budget.
    for (var i = 0; i < 65; i++) {
      final id = '$dir/bulk-$i';
      children.insert(i * 25, id);
      harness.store.put(id, _node(id, dir));
    }
    publish();
    expect(controller.visibleNodes.last, isNot(same(afterMove)));
    expect(original.map(_fields).toList(), originalFields);
  });

  test('separated duplicate IDs do not escape the reference fallback', () {
    final seed = _fixture(1, 2600);
    const dir = 'dir-0';
    final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
      ..replace(seed.entries);
    final strategy = WorkspaceExplorerFlattenStrategy();
    final initial = _data(store.snapshot());
    strategy.prepareUpdate(initial, store.takeChangedKeys());
    final original = strategy.flatten(data: initial, expandedIds: {dir});
    final children = List<String>.of(seed[dir]!.childIds);
    const inserted = 'dir-0/duplicate';
    children.insert(20, inserted);
    children.insert(2200, inserted);
    store.put(inserted, _node(inserted, dir));
    store.put(dir, seed[dir]!.copyWith(childIds: children));
    final next = _data(store.snapshot());
    strategy.prepareUpdate(next, store.takeChangedKeys());
    final actual = strategy.flatten(data: next, expandedIds: {dir});
    final expected = const _ReferenceFlatten().flatten(
      data: next,
      expandedIds: {dir},
    );
    _expectRows(actual, expected);
    expect(actual, isNot(isA<tree.IndexedVisibleRows>()));
    expect(actual.last, isNot(same(original.last)));
  });

  testWidgets(
    'separated equal-length edits preserve scroll anchor between regions',
    (tester) async {
      final seed = _fixture(1, 2600);
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      const dir = 'dir-0';
      harness.expand([dir]);
      final controller = harness.controller;
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      await tester.pumpWidget(
        MaterialApp(
          home: SizedBox(
            height: 240,
            child: tree.DirectoryTreeView(
              controller: controller,
              scrollController: scroll,
              showScrollbar: false,
              nodeBuilder: (context, node, state) => Text(
                node.name,
                key: ValueKey('text:${node.id}'),
                style: TextStyle(
                  color: state.isSelected ? Colors.red : Colors.black,
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final rowHeight = tree.DirectoryTreeTheme.of(
        tester.element(find.byType(tree.DirectoryTreeView)),
      ).rowHeight;
      const anchor = 'dir-0/file-1200.dart';
      final oldIndex = controller.indexOfNode(anchor);
      final offset = oldIndex * rowHeight + 2;
      scroll.jumpTo(offset);
      await tester.pumpAndSettle();
      harness.select(anchor);
      await tester.pumpAndSettle();
      final original = controller.visibleNodes;
      final anchorRow = original[oldIndex];
      final children = List<String>.of(seed[dir]!.childIds);
      const added = 'dir-0/before-anchor';
      children.insert(100, added);
      final removed = children.removeAt(2300);
      harness.store.put(added, _node(added, dir));
      harness.store.remove(removed);
      harness.store.put(dir, seed[dir]!.copyWith(childIds: children));
      harness.publish();
      await tester.pumpAndSettle();
      expect(controller.visibleNodes.length, original.length);
      expect(controller.indexOfNode(anchor), oldIndex + 1);
      expect(controller.visibleNodes[oldIndex + 1], same(anchorRow));
      expect(scroll.offset, closeTo(offset + rowHeight, 0.01));
      final finder = find.byKey(const ValueKey('text:$anchor'));
      expect(tester.widget<Text>(finder).style!.color, Colors.red);
      expect(tester.takeException(), isNull);
    },
  );

  test('batch validation scans shared wide child IDs once and retains collapsed rows', () {
    const dir = 'dir-0';
    const count = 6000;
    const edits = 40;
    ({int reads, int calls}) run(bool batch) {
      final nodes = _fixture(1, count);
      final children = _CountedChildIds(nodes[dir]!.childIds);
      nodes[dir] = nodes[dir]!.copyWith(childIds: children);
      final initial = _data(Map.unmodifiable(nodes));
      final strategy = WorkspaceExplorerFlattenStrategy(
        batchParentValidation: batch,
      );
      final oldRows = strategy.flatten(data: initial, expandedIds: {});
      final changed = <String>{};
      final nextNodes = Map<String, tree.TreeNode>.of(nodes);
      for (var i = count - edits; i < count; i++) {
        final id = '$dir/file-$i.dart';
        changed.add(id);
        nextNodes[id] = nodes[id]!.copyWith(name: 'updated-$i');
      }
      final next = _data(Map.unmodifiable(nextNodes));
      children.reads = 0;
      children.containsCalls = 0;
      strategy.prepareUpdate(next, changed);
      final rows = strategy.flatten(data: next, expandedIds: {});
      expect(rows, same(oldRows));
      final measured = (reads: children.reads, calls: children.containsCalls);
      _expectRows(
        rows,
        const _ReferenceFlatten().flatten(data: next, expandedIds: {}),
      );
      return measured;
    }

    final old = run(false);
    final next = run(true);
    expect(old.calls, edits * 2);
    expect(old.reads, 2 * edits * (2 * count - edits + 1) ~/ 2);
    expect(next.calls, 0);
    expect(next.reads, count);
  });

  test('wide validation keeps distinct old and new child lists separate', () {
    const dir = 'dir-0';
    final nodes = _fixture(1, 2600);
    final previousIds = _CountedChildIds(nodes[dir]!.childIds);
    nodes[dir] = nodes[dir]!.copyWith(childIds: previousIds);
    final strategy = WorkspaceExplorerFlattenStrategy();
    final initial = _data(Map.unmodifiable(nodes));
    final original = strategy.flatten(data: initial, expandedIds: {});
    final nextNodes = Map<String, tree.TreeNode>.of(nodes);
    final nextIds = List<String>.of(previousIds);
    final removed = nextIds.removeAt(20);
    nextNodes.remove(removed);
    const added = '$dir/new-file';
    nextIds.insert(80, added);
    nextNodes[added] = _node(added, dir);
    final changed = <String>{dir, removed, added};
    for (var i = 2580; i < 2600; i++) {
      final id = '$dir/file-$i.dart';
      nextNodes[id] = nodes[id]!.copyWith(name: 'edited-$i');
      changed.add(id);
    }
    final nextChildren = _CountedChildIds(nextIds);
    nextNodes[dir] = nodes[dir]!.copyWith(childIds: nextChildren);
    final next = _data(Map.unmodifiable(nextNodes));
    previousIds.reads = 0;
    strategy.prepareUpdate(next, changed);
    final rows = strategy.flatten(data: next, expandedIds: {});
    expect(previousIds.reads, 2600);
    expect(nextChildren.reads, 2600);
    expect(rows.length, 1);
    expect(rows.first, isNot(same(original.first)));
    _expectRows(
      rows,
      const _ReferenceFlatten().flatten(data: next, expandedIds: {}),
    );
    final expanded = strategy.flatten(data: next, expandedIds: {dir});
    _expectRows(
      expanded,
      const _ReferenceFlatten().flatten(data: next, expandedIds: {dir}),
    );
    expect(expanded.where((row) => row.id == removed), isEmpty);
    expect(expanded[81].id, added);
  });

  test('batch validation rejects missing deferred edges and ancestor cycles before cache reuse', () {
    const dir = 'dir-0';
    final nodes = _fixture(2, 2600);
    final strategy = WorkspaceExplorerFlattenStrategy();
    final initial = _data(Map.unmodifiable(nodes));
    final original = strategy.flatten(data: initial, expandedIds: {});
    final changed = Map<String, tree.TreeNode>.of(nodes);
    final changedIds = <String>{};
    // Several valid edges share the same wide parent. A later orphan
    // must still be verified even after its ancestors were memoized.
    for (var i = 0; i < 8; i++) {
      final id = '$dir/file-$i.dart';
      changed[id] = nodes[id]!.copyWith(name: 'valid-$i');
      changedIds.add(id);
    }
    const orphan = '$dir/orphan';
    changed[orphan] = _node(orphan, dir);
    changedIds.add(orphan);
    final invalid = _data(Map.unmodifiable(changed));
    strategy.prepareUpdate(invalid, changedIds);
    final fallback = strategy.flatten(data: invalid, expandedIds: {});
    _expectRows(
      fallback,
      const _ReferenceFlatten().flatten(data: invalid, expandedIds: {}),
    );
    expect(fallback.last, isNot(same(original.last)));

    // Rebuild a valid cache and then introduce a hidden parent cycle.
    final restored = strategy.flatten(data: initial, expandedIds: {});
    final cyclic = Map<String, tree.TreeNode>.of(nodes);
    cyclic['cycle-a'] = _node('cycle-a', 'cycle-b', children: ['cycle-b']);
    cyclic['cycle-b'] = _node('cycle-b', 'cycle-a', children: ['cycle-a']);
    final bad = _data(Map.unmodifiable(cyclic));
    strategy.prepareUpdate(bad, {'cycle-a', 'cycle-b'});
    final rejected = strategy.flatten(data: bad, expandedIds: {});
    _expectRows(
      rejected,
      const _ReferenceFlatten().flatten(data: bad, expandedIds: {}),
    );
    expect(rejected.last, isNot(same(restored.last)));
    final recovered = strategy.flatten(data: initial, expandedIds: {dir});
    _expectRows(
      recovered,
      const _ReferenceFlatten().flatten(data: initial, expandedIds: {dir}),
    );
  });

  test(
    'same-graph hidden expansion changes validate common ancestors once',
    () {
      const dir = 'dir-0';
      final nodes = _fixture(1, 2600);
      final ids = _CountedChildIds(nodes[dir]!.childIds);
      nodes[dir] = nodes[dir]!.copyWith(childIds: ids);
      final folders = <String>{};
      for (var i = 2590; i < 2600; i++) {
        final id = '$dir/file-$i.dart';
        final child = '$id/child';
        nodes[id] = _node(id, dir, children: [child]);
        nodes[child] = _node(child, id);
        folders.add(id);
      }
      final data = _data(Map.unmodifiable(nodes));
      final strategy = WorkspaceExplorerFlattenStrategy();
      final before = strategy.flatten(data: data, expandedIds: {});
      ids.reads = 0;
      final after = strategy.flatten(data: data, expandedIds: folders);
      expect(after, same(before));
      expect(ids.reads, 2600);
      expect(ids.containsCalls, 0);
      ids.reads = 0;
      expect(strategy.flatten(data: data, expandedIds: {}), same(before));
      expect(ids.reads, 2600);
      final visible = strategy.flatten(
        data: data,
        expandedIds: {dir, ...folders},
      );
      _expectRows(
        visible,
        const _ReferenceFlatten().flatten(
          data: data,
          expandedIds: {dir, ...folders},
        ),
      );
    },
  );

  test('warm direct-file index avoids full same-order child-list scans', () {
    const dir = 'dir-0';
    const count = 6000;
    const edits = 12;
    int run(bool indexed, bool warm) {
      final nodes = _fixture(1, count);
      final children = _CountedChildIds(nodes[dir]!.childIds);
      nodes[dir] = nodes[dir]!.copyWith(childIds: children);
      final initial = _data(Map.unmodifiable(nodes));
      final strategy = WorkspaceExplorerFlattenStrategy(
        indexedSameOrder: indexed,
        coldSameOrder: false,
      );
      final old = strategy.flatten(data: initial, expandedIds: {dir});
      expect(old, isA<tree.IndexedVisibleRows>());
      if (warm) {
        expect(
          (old as tree.IndexedVisibleRows).indexOfVisibleNode(
            '$dir/file-0.dart',
            initial,
          ),
          1,
        );
      }
      final changed = <String>{};
      final nextNodes = Map<String, tree.TreeNode>.of(nodes);
      for (var i = count - edits; i < count; i++) {
        final id = '$dir/file-$i.dart';
        changed.add(id);
        nextNodes[id] = nodes[id]!.copyWith(name: 'changed-$i');
      }
      final next = _data(Map.unmodifiable(nextNodes));
      children.reads = 0;
      children.containsCalls = 0;
      strategy.prepareUpdate(next, changed);
      final rows = strategy.flatten(data: next, expandedIds: {dir});
      final reads = children.reads;
      expect(children.containsCalls, 0);
      expect(rows[100], same(old[100]));
      expect(old.last.name, '$dir/file-${count - 1}.dart');
      expect(rows.last.name, 'changed-${count - 1}');
      _expectRows(
        rows,
        const _ReferenceFlatten().flatten(data: next, expandedIds: {dir}),
      );
      final lookup = rows as tree.IndexedVisibleRows;
      for (var i = 0; i < rows.length; i++) {
        expect(lookup.indexOfVisibleNode(rows[i].id, next), i);
      }
      return reads;
    }

    expect(run(false, true), count * 3);
    expect(run(true, false), count * 3);
    expect(run(true, true), edits * 2);
  });

  test(
    'nested spliced direct-file index supplies same-buffer membership evidence',
    () {
      const dir = 'dir-0';
      final nodes = _nestedFixture(1, 2600);
      final initial = _data(Map.unmodifiable(nodes));
      final expanded = {'outer', 'inner', dir};
      final strategy = WorkspaceExplorerFlattenStrategy();
      final original = strategy.flatten(data: initial, expandedIds: expanded);
      const added = '$dir/added';
      final nextNodes = Map<String, tree.TreeNode>.of(nodes);
      final children = _CountedChildIds([added, ...nodes[dir]!.childIds]);
      nextNodes[dir] = nodes[dir]!.copyWith(childIds: children);
      nextNodes[added] = _node(added, dir);
      final inserted = _data(Map.unmodifiable(nextNodes));
      strategy.prepareUpdate(inserted, {dir, added});
      final spliced = strategy.flatten(data: inserted, expandedIds: expanded);
      expect(spliced.last, same(original.last));
      expect(
        (spliced as tree.IndexedVisibleRows).indexOfVisibleNode(
          added,
          inserted,
        ),
        3,
      );

      const first = '$dir/file-1000.dart';
      const second = '$dir/file-2500.dart';
      final renamedNodes = Map<String, tree.TreeNode>.of(nextNodes);
      renamedNodes[first] = nodes[first]!.copyWith(name: 'first changed');
      renamedNodes[second] = nodes[second]!.copyWith(name: 'second changed');
      final renamed = _data(Map.unmodifiable(renamedNodes));
      children.reads = 0;
      children.containsCalls = 0;
      strategy.prepareUpdate(renamed, {first, second});
      final rows = strategy.flatten(data: renamed, expandedIds: expanded);
      expect(children.reads, 4);
      expect(children.containsCalls, 0);
      expect(rows.last, same(original.last));
      final indexed = rows as tree.IndexedVisibleRows;
      final a = indexed.indexOfVisibleNode(first, renamed);
      final b = indexed.indexOfVisibleNode(second, renamed);
      expect(rows[a].name, 'first changed');
      expect(rows[b].name, 'second changed');
      expect(spliced[a].name, first);
      expect(spliced[b].name, second);
      _expectRows(
        rows,
        const _ReferenceFlatten().flatten(data: renamed, expandedIds: expanded),
      );
    },
  );

  test(
    'same-order evidence cannot authorize missing links or changed file shapes',
    () {
      const dir = 'dir-0';
      final nodes = _fixture(2, 2600);
      final initial = _data(Map.unmodifiable(nodes));
      final expanded = {'dir-0', 'dir-1'};
      final strategy = WorkspaceExplorerFlattenStrategy();
      final original = strategy.flatten(data: initial, expandedIds: expanded);
      expect(
        (original as tree.IndexedVisibleRows).indexOfVisibleNode(
          '$dir/file-0.dart',
          initial,
        ),
        1,
      );

      // A newly introduced orphan is absent from the verified child buffer.
      const orphan = '$dir/orphan';
      final invalidNodes = Map<String, tree.TreeNode>.of(nodes);
      invalidNodes[orphan] = _node(orphan, dir);
      final invalid = _data(Map.unmodifiable(invalidNodes));
      strategy.prepareUpdate(invalid, {orphan});
      final rejected = strategy.flatten(data: invalid, expandedIds: expanded);
      _expectRows(
        rejected,
        const _ReferenceFlatten().flatten(data: invalid, expandedIds: expanded),
      );
      expect(rejected.last, isNot(same(original.last)));
      expect(rejected, isNot(isA<tree.IndexedVisibleRows>()));

      // A valid parent buffer can still contain a file that changes shape.
      final restored = strategy.flatten(data: initial, expandedIds: expanded);
      expect(
        (restored as tree.IndexedVisibleRows).indexOfVisibleNode(
          '$dir/file-0.dart',
          initial,
        ),
        1,
      );
      const converted = '$dir/file-1000.dart';
      final convertedNodes = Map<String, tree.TreeNode>.of(nodes);
      convertedNodes[converted] = _node(converted, dir, children: []);
      final convertedData = _data(Map.unmodifiable(convertedNodes));
      strategy.prepareUpdate(convertedData, {converted});
      final convertedRows = strategy.flatten(
        data: convertedData,
        expandedIds: expanded,
      );
      _expectRows(
        convertedRows,
        const _ReferenceFlatten().flatten(
          data: convertedData,
          expandedIds: expanded,
        ),
      );
      expect(convertedRows[1001].type, tree.NodeType.folder);
      expect(convertedRows[1001], isNot(same(restored[1001])));
      expect(convertedRows.last, same(restored.last));

      // A different list identity is not authorized by the old index.
      final base = strategy.flatten(data: initial, expandedIds: expanded);
      expect(
        (base as tree.IndexedVisibleRows).indexOfVisibleNode(
          '$dir/file-0.dart',
          initial,
        ),
        1,
      );
      final children = List<String>.of(nodes[dir]!.childIds);
      final moved = children.removeAt(20);
      children.insert(2200, moved);
      final counted = _CountedChildIds(children);
      final reorderedNodes = Map<String, tree.TreeNode>.of(nodes);
      reorderedNodes[dir] = nodes[dir]!.copyWith(childIds: counted);
      final reordered = _data(Map.unmodifiable(reorderedNodes));
      strategy.prepareUpdate(reordered, {dir});
      final rows = strategy.flatten(data: reordered, expandedIds: expanded);
      expect(counted.reads, greaterThanOrEqualTo(2600));
      expect(
        (rows as tree.IndexedVisibleRows).indexOfVisibleNode(moved, reordered),
        2201,
      );
      _expectRows(
        rows,
        const _ReferenceFlatten().flatten(
          data: reordered,
          expandedIds: expanded,
        ),
      );
      expect(rows.last, same(base.last));
    },
  );

  test('cold same-order metadata uses one validation scan and stays lazy', () {
    const dir = 'dir-0';
    const count = 6000;
    const edits = 12;
    final nodes = _fixture(1, count);
    final ids = _CountedChildIds(nodes[dir]!.childIds);
    nodes[dir] = nodes[dir]!.copyWith(childIds: ids);
    final strategy = WorkspaceExplorerFlattenStrategy();
    final initial = _data(Map.unmodifiable(nodes));
    final original = strategy.flatten(data: initial, expandedIds: {dir});
    expect(original, isA<tree.IndexedVisibleRows>());
    final current = Map<String, tree.TreeNode>.of(nodes);
    final changed = <String>{};
    for (var i = count - edits; i < count; i++) {
      final id = '$dir/file-$i.dart';
      current[id] = nodes[id]!.copyWith(name: 'batch-$i');
      changed.add(id);
    }
    final next = _data(Map.unmodifiable(current));
    ids.reads = 0;
    ids.containsCalls = 0;
    strategy.prepareUpdate(next, changed);
    final rows = strategy.flatten(data: next, expandedIds: {dir});
    expect(ids.reads, count);
    expect(ids.containsCalls, 0);
    expect(rows[100], same(original[100]));
    expect(rows.last.name, 'batch-${count - 1}');
    expect(original.last.name, '$dir/file-${count - 1}.dart');

    // No index lookup yet. A near-front edit scans only to the requested
    // slot, proving the first publication did not warm the full ID map.
    const first = '$dir/file-2.dart';
    current[first] = nodes[first]!.copyWith(name: 'front');
    final third = _data(Map.unmodifiable(current));
    ids.reads = 0;
    strategy.prepareUpdate(third, {first});
    final front = strategy.flatten(data: third, expandedIds: {dir});
    expect(ids.reads, 3);
    expect(front[3].name, 'front');
    expect(front.last, same(rows.last));

    current[dir] = nodes[dir]!.copyWith(name: 'renamed directory');
    final headerData = _data(Map.unmodifiable(current));
    ids.reads = 0;
    strategy.prepareUpdate(headerData, {dir});
    final header = strategy.flatten(data: headerData, expandedIds: {dir});
    expect(ids.reads, 0);
    expect(header.first.name, 'renamed directory');
    expect(header[3], same(front[3]));
    expect(header.last, same(rows.last));

    // An explicit lookup warms the existing index; subsequent edits
    // should use the Phase 48 indexed path, not another cold scan.
    final indexed = header as tree.IndexedVisibleRows;
    expect(indexed.indexOfVisibleNode(first, headerData), 3);
    // An overlay hit alone does not initialize the compact base index.
    expect(indexed.indexOfVisibleNode('$dir/file-100.dart', headerData), 101);
    const last = '$dir/file-5999.dart';
    current[last] = nodes[last]!.copyWith(name: 'warm');
    final warmData = _data(Map.unmodifiable(current));
    ids.reads = 0;
    strategy.prepareUpdate(warmData, {last});
    final warm = strategy.flatten(data: warmData, expandedIds: {dir});
    expect(ids.reads, 2);
    expect(warm.last.name, 'warm');
    _expectRows(
      warm,
      const _ReferenceFlatten().flatten(data: warmData, expandedIds: {dir}),
    );
    final result = warm as tree.IndexedVisibleRows;
    for (var i = 0; i < warm.length; i++) {
      expect(result.indexOfVisibleNode(warm[i].id, warmData), i);
    }
    expect(rows.last.name, 'batch-${count - 1}');
  });

  test('cold nested positions isolate sibling buffers and fall back on invalid links', () {
    final nodes = _nestedFixture(2, 2600);
    const a = 'dir-0';
    const b = 'dir-1';
    final aIds = _CountedChildIds(nodes[a]!.childIds);
    final bIds = _CountedChildIds(nodes[b]!.childIds);
    nodes[a] = nodes[a]!.copyWith(childIds: aIds);
    nodes[b] = nodes[b]!.copyWith(childIds: bIds);
    final expanded = {'outer', 'inner', a, b};
    final strategy = WorkspaceExplorerFlattenStrategy();
    final initial = _data(Map.unmodifiable(nodes));
    final original = strategy.flatten(data: initial, expandedIds: expanded);
    final current = Map<String, tree.TreeNode>.of(nodes);
    const first = '$a/file-2599.dart';
    const second = '$b/file-5.dart';
    current[first] = nodes[first]!.copyWith(name: 'a changed');
    current[second] = nodes[second]!.copyWith(name: 'b changed');
    final next = _data(Map.unmodifiable(current));
    aIds.reads = 0;
    bIds.reads = 0;
    strategy.prepareUpdate(next, {first, second});
    final rows = strategy.flatten(data: next, expandedIds: expanded);
    expect(aIds.reads, 2600);
    expect(bIds.reads, 6);
    expect(rows[100], same(original[100]));
    expect(rows.last, same(original.last));
    _expectRows(
      rows,
      const _ReferenceFlatten().flatten(data: next, expandedIds: expanded),
    );

    // A malformed orphan cannot become a verified position.
    const orphan = '$a/orphan';
    final invalid = _data(
      Map.unmodifiable({...current, orphan: _node(orphan, a)}),
    );
    strategy.prepareUpdate(invalid, {orphan});
    final rejected = strategy.flatten(data: invalid, expandedIds: expanded);
    expect(rejected, isNot(isA<tree.IndexedVisibleRows>()));
    _expectRows(
      rejected,
      const _ReferenceFlatten().flatten(data: invalid, expandedIds: expanded),
    );

    final restored = strategy.flatten(data: next, expandedIds: expanded);
    // Changing a child from file to folder with unchanged child-list
    // identity must fail the direct-file patch and rebuild only that branch.
    current[first] = _node(first, a, children: []);
    final converted = _data(Map.unmodifiable(current));
    strategy.prepareUpdate(converted, {first});
    final convertedRows = strategy.flatten(
      data: converted,
      expandedIds: expanded,
    );
    _expectRows(
      convertedRows,
      const _ReferenceFlatten().flatten(data: converted, expandedIds: expanded),
    );
    expect(convertedRows.last, same(restored.last));
    expect(
      convertedRows.firstWhere((row) => row.id == first).type,
      tree.NodeType.folder,
    );
  });

  test('cold same-order patch preserves bounded overlay compaction and distinct-list fallback', () {
    const dir = 'dir-0';
    final nodes = _fixture(1, 2600);
    final ids = _CountedChildIds(nodes[dir]!.childIds);
    nodes[dir] = nodes[dir]!.copyWith(childIds: ids);
    final strategy = WorkspaceExplorerFlattenStrategy();
    final initial = _data(Map.unmodifiable(nodes));
    final original = strategy.flatten(data: initial, expandedIds: {dir});
    final current = Map<String, tree.TreeNode>.of(nodes);
    final originalFields = original.map(_fields).toList();
    var previous = original;
    for (var batch = 0; batch < 17; batch++) {
      final changed = <String>{};
      for (var i = 0; i < 32; i++) {
        final id = '$dir/file-${batch * 32 + i}.dart';
        current[id] = nodes[id]!.copyWith(name: 'batch-$batch-$i');
        changed.add(id);
      }
      final next = _data(Map.unmodifiable(current));
      strategy.prepareUpdate(next, changed);
      final rows = strategy.flatten(data: next, expandedIds: {dir});
      if (batch < 16) {
        expect(rows.last, same(original.last));
      } else {
        expect(rows.last, isNot(same(previous.last)));
      }
      previous = rows;
    }
    expect(original.map(_fields).toList(), originalFields);
    final reorderedIds = List<String>.of(ids);
    final moved = reorderedIds.removeAt(20);
    reorderedIds.insert(2300, moved);
    final reordered = _CountedChildIds(reorderedIds);
    current[dir] = nodes[dir]!.copyWith(childIds: reordered);
    final next = _data(Map.unmodifiable(current));
    strategy.prepareUpdate(next, {dir});
    final rows = strategy.flatten(data: next, expandedIds: {dir});
    expect(reordered.reads, greaterThanOrEqualTo(2600));
    _expectRows(
      rows,
      const _ReferenceFlatten().flatten(data: next, expandedIds: {dir}),
    );
    expect(
      (rows as tree.IndexedVisibleRows).indexOfVisibleNode(moved, next),
      2301,
    );
  });

  test('streaming full flatten reads wide direct child IDs once and retains sparse updates', () {
    const dir = 'dir-0';
    const count = 6000;
    final nodes = _fixture(1, count);
    final ids = _CountedChildIds(nodes[dir]!.childIds);
    nodes[dir] = nodes[dir]!.copyWith(childIds: ids);
    final data = _data(Map.unmodifiable(nodes));
    final baseline = WorkspaceExplorerFlattenStrategy(
      streamingBranchRows: false,
    );
    final strategy = WorkspaceExplorerFlattenStrategy();
    ids.reads = 0;
    final old = baseline.flatten(data: data, expandedIds: {dir});
    expect(ids.reads, count * 2);
    ids.reads = 0;
    final rows = strategy.flatten(data: data, expandedIds: {dir});
    expect(ids.reads, count);
    expect(rows, isA<tree.IndexedVisibleRows>());
    _expectRows(rows, old);
    _expectRows(
      rows,
      const _ReferenceFlatten().flatten(data: data, expandedIds: {dir}),
    );
    final fields = rows.map(_fields).toList();

    // Unknown change sets must create a fresh compact snapshot.
    const changedId = '$dir/file-5999.dart';
    final changed = Map<String, tree.TreeNode>.of(nodes);
    changed[changedId] = nodes[changedId]!.copyWith(name: 'replaced');
    final next = _data(Map.unmodifiable(changed));
    ids.reads = 0;
    strategy.prepareUpdate(next, null);
    final rebuilt = strategy.flatten(data: next, expandedIds: {dir});
    expect(ids.reads, count);
    expect(rebuilt.last.name, 'replaced');
    expect(rebuilt[100], isNot(same(rows[100])));
    expect(rows.map(_fields).toList(), fields);
    final lookup = rebuilt as tree.IndexedVisibleRows;
    expect(lookup.indexOfVisibleNode(changedId, next), count);
    changed[changedId] = nodes[changedId]!.copyWith(name: 'sparse');
    final third = _data(Map.unmodifiable(changed));
    ids.reads = 0;
    strategy.prepareUpdate(third, {changedId});
    final updated = strategy.flatten(data: third, expandedIds: {dir});
    expect(ids.reads, 2);
    expect(updated.last.name, 'sparse');
    expect(updated[100], same(rebuilt[100]));
    _expectRows(
      updated,
      const _ReferenceFlatten().flatten(data: third, expandedIds: {dir}),
    );
  });

  test('streaming full flatten preserves mixed branches and deep preorder', () {
    const dir = 'dir-0';
    final nodes = _fixture(1, 2600);
    final children = List<String>.of(nodes[dir]!.childIds);
    const placeholder = '${_placeholder}hidden';
    const visibleThroughPlaceholder = 'visible-through-placeholder';
    children.insert(12, placeholder);
    nodes[placeholder] = _node(
      placeholder,
      dir,
      children: [visibleThroughPlaceholder],
    );
    nodes[visibleThroughPlaceholder] = _node(
      visibleThroughPlaceholder,
      placeholder,
    );
    const hidden = 'hidden-folder';
    children.insert(40, hidden);
    nodes[hidden] = _node(hidden, dir, children: ['hidden-file']);
    nodes['hidden-file'] = _node('hidden-file', hidden);
    const first = 'deep-0';
    children.insert(150, first);
    final expanded = <String>{dir, placeholder};
    for (var i = 0; i < 300; i++) {
      final id = 'deep-$i';
      final parent = i == 0 ? dir : 'deep-${i - 1}';
      final next = i == 299 ? 'deep-leaf' : 'deep-${i + 1}';
      final sibling = 'deep-sibling-$i';
      nodes[id] = _node(id, parent, children: [next, sibling]);
      nodes[sibling] = _node(sibling, id);
      expanded.add(id);
    }
    nodes['deep-leaf'] = _node('deep-leaf', 'deep-299');
    nodes[dir] = nodes[dir]!.copyWith(childIds: children);
    final data = _data(Map.unmodifiable(nodes));
    final baseline = WorkspaceExplorerFlattenStrategy(
      streamingBranchRows: false,
    );
    final strategy = WorkspaceExplorerFlattenStrategy();
    final expected = baseline.flatten(data: data, expandedIds: expanded);
    final rows = strategy.flatten(data: data, expandedIds: expanded);
    _expectRows(rows, expected);
    _expectRows(
      rows,
      const _ReferenceFlatten().flatten(data: data, expandedIds: expanded),
    );
    expect(
      rows.where((row) => row.id == placeholder || row.id == 'hidden-file'),
      isEmpty,
    );
    expect(
      rows.firstWhere((row) => row.id == visibleThroughPlaceholder).depth,
      2,
    );
    expect(rows.firstWhere((row) => row.id == 'deep-leaf').depth, 301);
    final leaf = rows.indexWhere((row) => row.id == 'deep-leaf');
    expect(rows[leaf + 1].id, 'deep-sibling-299');
    expect(rows[leaf + 300].id, 'deep-sibling-0');
    expect(rows.last.id, '$dir/file-2599.dart');
    final collapsed = strategy.flatten(data: data, expandedIds: {});
    _expectRows(
      collapsed,
      const _ReferenceFlatten().flatten(data: data, expandedIds: {}),
    );
    final reopened = strategy.flatten(data: data, expandedIds: expanded);
    _expectRows(reopened, expected);
  });

  test('streaming full flatten rejects duplicate, missing and mismatched child links', () {
    const dir = 'dir-0';
    final seed = _fixture(2, 2600);
    for (final malformed in ['duplicate', 'missing', 'parent', 'id']) {
      final nodes = Map<String, tree.TreeNode>.of(seed);
      final children = List<String>.of(nodes[dir]!.childIds);
      const target = '$dir/file-2500.dart';
      switch (malformed) {
        case 'duplicate':
          children.add(target);
        case 'missing':
          nodes.remove(target);
        case 'parent':
          nodes[target] = _node(target, 'dir-1');
        case 'id':
          nodes[target] = _node('wrong-id', dir);
      }
      nodes[dir] = nodes[dir]!.copyWith(childIds: children);
      final data = _data(Map.unmodifiable(nodes));
      final strategy = WorkspaceExplorerFlattenStrategy();
      final baseline = WorkspaceExplorerFlattenStrategy(
        streamingBranchRows: false,
      );
      final expanded = {dir, 'dir-1'};
      if (malformed == 'missing') {
        // The upstream reference traversal uses nodes[id]!. Preserve
        // its existing failure semantics, but never retain a bad cache.
        expect(
          () => strategy.flatten(data: data, expandedIds: expanded),
          throwsA(isA<TypeError>()),
        );
        expect(
          () => baseline.flatten(data: data, expandedIds: expanded),
          throwsA(isA<TypeError>()),
        );
      } else {
        final rows = strategy.flatten(data: data, expandedIds: expanded);
        _expectRows(rows, baseline.flatten(data: data, expandedIds: expanded));
        _expectRows(
          rows,
          const _ReferenceFlatten().flatten(data: data, expandedIds: expanded),
        );
        expect(rows, isNot(isA<tree.IndexedVisibleRows>()));
      }
      final restored = _data(Map.unmodifiable(seed));
      strategy.prepareUpdate(restored, null);
      final recovered = strategy.flatten(data: restored, expandedIds: expanded);
      expect(recovered, isA<tree.IndexedVisibleRows>());
      _expectRows(
        recovered,
        const _ReferenceFlatten().flatten(
          data: restored,
          expandedIds: expanded,
        ),
      );
    }
  });

  test('wide root files keep the private header hidden and reuse cold and warm metadata rows', () {
    const count = 6000;
    final nodes = _wideRootFixture(count);
    final ids = _CountedChildIds(nodes[_root]!.childIds);
    nodes[_root] = nodes[_root]!.copyWith(childIds: ids);
    final initial = _data(Map.unmodifiable(nodes));
    final strategy = WorkspaceExplorerFlattenStrategy();
    final original = strategy.flatten(data: initial, expandedIds: {});
    expect(ids.reads, count);
    expect(original.length, count);
    expect(original.every((row) => row.depth == 0), isTrue);
    expect(original.first.id, 'file-0.dart');
    final indexed = original as tree.IndexedVisibleRows;
    expect(indexed.indexOfVisibleNode(_root, initial), -1);
    expect(() => original[-1], throwsRangeError);
    expect(() => original[count], throwsRangeError);
    expect(() => original.getRange(-1, 2), throwsRangeError);
    expect(() => original.getRange(0, count + 1), throwsRangeError);
    expect(() => original[0] = original[1], throwsUnsupportedError);
    expect(original.getRange(0, 0), isEmpty);
    expect(original.getRange(count, count), isEmpty);

    final nextNodes = Map<String, tree.TreeNode>.of(nodes);
    nextNodes['file-2.dart'] = nodes['file-2.dart']!.copyWith(
      name: 'cold edit',
    );
    final next = _data(Map.unmodifiable(nextNodes));
    ids.reads = 0;
    strategy.prepareUpdate(next, {'file-2.dart'});
    final cold = strategy.flatten(data: next, expandedIds: {});
    expect(ids.reads, 3);
    expect(cold[2].name, 'cold edit');
    expect(cold[0], same(original[0]));
    expect(original[2].name, 'file-2.dart');

    nextNodes[_root] = nodes[_root]!.copyWith(name: 'renamed hidden root');
    final renamed = _data(Map.unmodifiable(nextNodes));
    ids.reads = 0;
    strategy.prepareUpdate(renamed, {_root});
    final headerOnly = strategy.flatten(data: renamed, expandedIds: {});
    expect(ids.reads, 0);
    expect(headerOnly.first, same(cold.first));
    expect(headerOnly.last, same(cold.last));
    final warmIndex = headerOnly as tree.IndexedVisibleRows;
    expect(warmIndex.indexOfVisibleNode('file-100.dart', renamed), 100);

    nextNodes['file-5999.dart'] = nodes['file-5999.dart']!.copyWith(
      name: 'warm edit',
    );
    final warmData = _data(Map.unmodifiable(nextNodes));
    ids.reads = 0;
    strategy.prepareUpdate(warmData, {'file-5999.dart'});
    final warm = strategy.flatten(data: warmData, expandedIds: {});
    expect(ids.reads, 1);
    expect(warm.last.name, 'warm edit');
    expect(warm.first, same(original.first));
    expect(strategy.flatten(data: warmData, expandedIds: {_root}), same(warm));
    _expectRows(
      warm,
      const _ReferenceFlatten().flatten(data: warmData, expandedIds: {}),
    );
    final lookup = warm as tree.IndexedVisibleRows;
    for (var i = 0; i < warm.length; i++) {
      expect(lookup.indexOfVisibleNode(warm[i].id, warmData), i);
    }
    expect(lookup.indexOfVisibleNode(_root, warmData), -1);
    expect(lookup.indexOfVisibleNode('missing', warmData), -1);
    expect(
      warm.getRange(0, 4).map(_fields).toList(),
      warm.take(4).map(_fields).toList(),
    );
    expect(
      warm.getRange(count - 3, count).map(_fields).toList(),
      warm.skip(count - 3).map(_fields).toList(),
    );
  });

  testWidgets(
    'wide root splices preserve zero-based selection and scroll anchors',
    (tester) async {
      final seed = _wideRootFixture(2600);
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      final controller = harness.controller;
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      await tester.pumpWidget(
        MaterialApp(
          home: SizedBox(
            height: 240,
            child: tree.DirectoryTreeView(
              controller: controller,
              scrollController: scroll,
              showScrollbar: false,
              nodeBuilder: (context, node, state) => Text(
                node.name,
                key: ValueKey('text:${node.id}'),
                style: TextStyle(
                  color: state.isSelected ? Colors.red : Colors.black,
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final rowHeight = tree.DirectoryTreeTheme.of(
        tester.element(find.byType(tree.DirectoryTreeView)),
      ).rowHeight;
      const anchor = 'file-1200.dart';
      expect(controller.indexOfNode(anchor), 1200);
      final offset = 1200 * rowHeight + 2;
      scroll.jumpTo(offset);
      await tester.pumpAndSettle();
      harness.select(anchor);
      await tester.pumpAndSettle();
      final original = controller.visibleNodes;
      final originalFields = original.map(_fields).toList();
      final anchorRow = original[1200];
      final children = List<String>.of(seed[_root]!.childIds);
      const first = 'before-anchor.dart';
      children.insert(100, first);
      final removed = children.removeAt(2300);
      harness.store.put(first, _node(first, _root));
      harness.store.remove(removed);
      harness.store.put(
        _root,
        seed[_root]!.copyWith(childIds: List.of(children)),
      );
      harness.publish();
      await tester.pumpAndSettle();
      expect(controller.visibleNodes.length, original.length);
      expect(controller.indexOfNode(first), 100);
      expect(controller.indexOfNode(removed), -1);
      expect(controller.indexOfNode(anchor), 1201);
      expect(controller.visibleNodes[1201], same(anchorRow));
      expect(controller.visibleNodes.last, same(original.last));
      expect(scroll.offset, closeTo(offset + rowHeight, 0.01));
      expect(
        tester
            .widget<Text>(find.byKey(const ValueKey('text:$anchor')))
            .style!
            .color,
        Colors.red,
      );

      // A growing edit in two separated regions reuses the previous
      // immutable pieces and reintroduces a previously removed ID.
      children.insert(10, removed);
      const extra = 'after-anchor.dart';
      children.insert(2000, extra);
      harness.store.put(removed, _node(removed, _root, name: 'reintroduced'));
      harness.store.put(extra, _node(extra, _root));
      harness.store.put(
        _root,
        seed[_root]!.copyWith(childIds: List.of(children)),
      );
      harness.publish();
      await tester.pumpAndSettle();
      expect(controller.indexOfNode(removed), 10);
      expect(controller.indexOfNode(anchor), 1202);
      expect(controller.visibleNodes[1202], same(anchorRow));
      expect(scroll.offset, closeTo(offset + 2 * rowHeight, 0.01));
      expect(controller.indexOfNode(_root), -1);
      controller.selectRange(anchorId: removed, toId: first);
      harness.reference.selectRange(anchorId: removed, toId: first);
      harness.check();
      expect(controller.selection.selectedIds, isNot(contains(_root)));
      expect(original.map(_fields).toList(), originalFields);
      expect(tester.takeException(), isNull);
    },
  );

  test(
    'wide root file snapshots transition through the threshold and mixed rows',
    () {
      final seed = _wideRootFixture(2050);
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      final controller = harness.controller;
      final initial = controller.visibleNodes;
      expect(initial, isA<tree.IndexedVisibleRows>());
      final children = List<String>.of(seed[_root]!.childIds);
      void publish() {
        harness.store.put(
          _root,
          seed[_root]!.copyWith(childIds: List.of(children)),
        );
        harness.publish();
        expect(controller.indexOfNode(_root), -1);
      }

      harness.store.remove(children.removeLast());
      harness.store.remove(children.removeLast());
      publish();
      expect(controller.visibleNodes.length, 2048);
      expect(controller.visibleNodes.first, isNot(same(initial.first)));
      const newFile = 'new.dart';
      children.add(newFile);
      harness.store.put(newFile, _node(newFile, _root));
      publish();
      expect(controller.visibleNodes.length, 2049);
      expect(controller.visibleNodes, isA<tree.IndexedVisibleRows>());
      final pure = controller.visibleNodes;

      const folder = 'mixed-folder';
      const leaf = 'mixed-leaf.dart';
      children.insert(25, folder);
      harness.store.put(folder, _node(folder, _root, children: [leaf]));
      harness.store.put(leaf, _node(leaf, folder));
      publish();
      expect(controller.visibleNodes, isA<tree.IndexedVisibleRows>());
      harness.expand([folder]);
      expect(controller.visibleNodes[26].id, leaf);
      expect(controller.visibleNodes[26].depth, 1);
      harness.filter('mixed-leaf');
      expect(controller.visibleNodes.any((row) => row.id == leaf), isTrue);
      harness.filter('');
      children.remove(folder);
      harness.store.remove(folder);
      harness.store.remove(leaf);
      publish();
      expect(controller.visibleNodes.length, pure.length);
      expect(controller.visibleNodes, isA<tree.IndexedVisibleRows>());
      expect(controller.visibleNodes.first, isNot(same(pure.first)));
      expect(initial.length, 2050);
      expect(initial.last.id, 'file-2049.dart');
    },
  );

  test('wide root rebuilds reject malformed child IDs and preserve reference recovery', () {
    final seed = _wideRootFixture(2600);
    final initial = _data(Map.unmodifiable(seed));
    for (final malformed in [
      'duplicate',
      'wrong-parent',
      'wrong-id',
      'missing',
      'placeholder',
    ]) {
      final strategy = WorkspaceExplorerFlattenStrategy();
      final original = strategy.flatten(data: initial, expandedIds: {});
      expect(original, isA<tree.IndexedVisibleRows>());
      // Ensure the incremental path also sees a warm base index.
      expect(
        (original as tree.IndexedVisibleRows).indexOfVisibleNode(
          'file-0.dart',
          initial,
        ),
        0,
      );
      final nodes = Map<String, tree.TreeNode>.of(seed);
      final children = List<String>.of(seed[_root]!.childIds);
      const target = 'file-2500.dart';
      final changed = <String>{_root, target};
      switch (malformed) {
        case 'duplicate':
          children.add(target);
        case 'wrong-parent':
          nodes[target] = _node(target, 'detached');
        case 'wrong-id':
          nodes[target] = _node('wrong-id', _root);
        case 'missing':
          nodes.remove(target);
        case 'placeholder':
          const placeholder = '${_placeholder}root-child';
          children.add(placeholder);
          nodes[placeholder] = _node(placeholder, _root);
          changed.add(placeholder);
      }
      nodes[_root] = seed[_root]!.copyWith(childIds: children);
      final next = _data(Map.unmodifiable(nodes));
      strategy.prepareUpdate(next, changed);
      if (malformed == 'missing') {
        expect(
          () => strategy.flatten(data: next, expandedIds: {}),
          throwsA(isA<TypeError>()),
        );
      } else {
        final actual = strategy.flatten(data: next, expandedIds: {});
        expect(actual, isNot(isA<tree.IndexedVisibleRows>()));
        _expectRows(
          actual,
          const _ReferenceFlatten().flatten(data: next, expandedIds: {}),
        );
      }
      strategy.prepareUpdate(initial, null);
      final recovered = strategy.flatten(data: initial, expandedIds: {});
      expect(recovered, isA<tree.IndexedVisibleRows>());
      expect(recovered.first, isNot(same(original.first)));
      _expectRows(recovered, original);
    }
  });

  test(
    'benchmark wide root file incremental publications',
    () {
      final seed = _wideRootFixture(40000);
      const updates = 12;
      for (final structural in [false, true]) {
        ({int initial, int elapsed, List<Object> rows}) run(bool wide) {
          final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
            ..replace(seed.entries);
          final strategy = WorkspaceExplorerFlattenStrategy(
            wideRootFiles: wide,
            wideMixedRoot: false,
          );
          final initial = _data(store.snapshot());
          strategy.prepareUpdate(initial, store.takeChangedKeys());
          final initialWatch = Stopwatch()..start();
          final controller = tree.DirectoryTreeController(
            data: initial,
            flattenStrategy: strategy,
            immutableVisibleRows: true,
            lazyLookupIndexes: true,
          );
          final firstIndex = controller.indexOfNode('file-0.dart');
          initialWatch.stop();
          expect(firstIndex, 0);
          final stable = controller.visibleNodes.last;
          var children = List<String>.of(seed[_root]!.childIds);
          var elapsed = 0;
          for (var batch = 0; batch < updates; batch++) {
            final watch = Stopwatch()..start();
            if (structural) {
              children = List<String>.of(children);
              final addedA = 'insert-a-$batch';
              final addedB = 'insert-b-$batch';
              final removedA = children.removeAt(10000 + batch);
              final removedB = children.removeAt(34000 + batch);
              children.insert(100 + batch, addedA);
              children.insert(23000 + batch, addedB);
              store.remove(removedA);
              store.remove(removedB);
              store.put(addedA, _node(addedA, _root));
              store.put(addedB, _node(addedB, _root));
              store.put(_root, seed[_root]!.copyWith(childIds: children));
            }
            final edits = structural ? 1 : 24;
            for (var i = 0; i < edits; i++) {
              final id = children[39000 - batch * 3 - i];
              store.put(id, seed[id]!.copyWith(name: 'batch-$batch-$i'));
            }
            final data = _data(store.snapshot());
            strategy.prepareUpdate(data, store.takeChangedKeys());
            controller.rebuild(data);
            final index = controller.indexOfNode(children[39000 - batch * 3]);
            final row = controller.visibleNodes[index];
            watch.stop();
            elapsed += watch.elapsedMicroseconds;
            expect(index, 39000 - batch * 3);
            expect(row.name, 'batch-$batch-0');
            expect(controller.indexOfNode(_root), -1);
            if (wide) expect(controller.visibleNodes.last, same(stable));
          }
          final fields = controller.visibleNodes.map(_fields).toList();
          for (var i = 0; i < controller.visibleNodes.length; i += 337) {
            expect(controller.indexOfNode(controller.visibleNodes[i].id), i);
          }
          controller.dispose();
          return (
            initial: initialWatch.elapsedMicroseconds,
            elapsed: elapsed,
            rows: fields,
          );
        }

        final reference = run(false);
        expect(run(true).rows, reference.rows);
        final oldInitial = <int>[];
        final newInitial = <int>[];
        final before = <int>[];
        final after = <int>[];
        for (var sample = 0; sample < 7; sample++) {
          for (final wide in sample.isEven ? [false, true] : [true, false]) {
            final measured = run(wide);
            expect(measured.rows, reference.rows);
            (wide ? newInitial : oldInitial).add(measured.initial);
            (wide ? after : before).add(measured.elapsed);
          }
        }
        double median(List<int> values) {
          values.sort();
          return values[values.length ~/ 2] / 1000;
        }

        final oldMs = median(before);
        final newMs = median(after);
        // ignore: avoid_print
        print(
          'Explorer wide root structural=$structural nodes=${seed.length} visible=${reference.rows.length} updates=$updates initial_old_ms=${median(oldInitial).toStringAsFixed(3)} initial_new_ms=${median(newInitial).toStringAsFixed(3)} old_ms=${oldMs.toStringAsFixed(3)} new_ms=${newMs.toStringAsFixed(3)} speedup=${(oldMs / newMs).toStringAsFixed(2)}x',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'benchmark streaming complete branch construction',
    () {
      for (final nested in [false, true]) {
        final nodes = nested ? _nestedFixture(200, 200) : _fixture(1, 40000);
        final data = _data(Map.unmodifiable(nodes));
        final next = _data(data.nodes);
        final expanded = nested
            ? {'outer', 'inner', ...nodes['inner']!.childIds}
            : {'dir-0'};
        final reference = const _ReferenceFlatten().flatten(
          data: data,
          expandedIds: expanded,
        );
        ({int cold, int rebuild}) run(bool streaming) {
          var cold = 0;
          var rebuild = 0;
          for (var i = 0; i < 4; i++) {
            final strategy = WorkspaceExplorerFlattenStrategy(
              streamingBranchRows: streaming,
            );
            final watch = Stopwatch()..start();
            final first = strategy.flatten(data: data, expandedIds: expanded);
            watch.stop();
            cold += watch.elapsedMicroseconds;
            strategy.prepareUpdate(next, null);
            watch
              ..reset()
              ..start();
            final second = strategy.flatten(data: next, expandedIds: expanded);
            watch.stop();
            rebuild += watch.elapsedMicroseconds;
            expect(first.length, reference.length);
            expect(second.length, reference.length);
            expect(first.last, isNot(same(second.last)));
            _expectRows(first, reference);
            _expectRows(second, reference);
            final indexed = second as tree.IndexedVisibleRows;
            for (var j = 0; j < second.length; j += 337) {
              expect(indexed.indexOfVisibleNode(second[j].id, next), j);
            }
          }
          return (cold: cold, rebuild: rebuild);
        }

        run(false);
        run(true);
        final oldCold = <int>[];
        final newCold = <int>[];
        final oldRebuild = <int>[];
        final newRebuild = <int>[];
        for (var sample = 0; sample < 7; sample++) {
          for (final streaming
              in sample.isEven ? [false, true] : [true, false]) {
            final measured = run(streaming);
            (streaming ? newCold : oldCold).add(measured.cold);
            (streaming ? newRebuild : oldRebuild).add(measured.rebuild);
          }
        }
        double median(List<int> samples) {
          samples.sort();
          return samples[samples.length ~/ 2] / 4000;
        }

        final beforeCold = median(oldCold);
        final afterCold = median(newCold);
        final beforeRebuild = median(oldRebuild);
        final afterRebuild = median(newRebuild);
        // ignore: avoid_print
        print(
          'Explorer streaming full flatten nested=$nested nodes=${nodes.length} visible=${reference.length} cold_old_ms=${beforeCold.toStringAsFixed(3)} cold_new_ms=${afterCold.toStringAsFixed(3)} cold_speedup=${(beforeCold / afterCold).toStringAsFixed(2)}x rebuild_old_ms=${beforeRebuild.toStringAsFixed(3)} rebuild_new_ms=${afterRebuild.toStringAsFixed(3)} rebuild_speedup=${(beforeRebuild / afterRebuild).toStringAsFixed(2)}x',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'benchmark cold same-order metadata publications',
    () {
      final seed = _fixture(1, 40000);
      const dir = 'dir-0';
      const updates = 12;
      const perUpdate = 24;
      ({int elapsed, List<Object> rows}) run(bool cold) {
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        final strategy = WorkspaceExplorerFlattenStrategy(coldSameOrder: cold);
        final initial = _data(store.snapshot());
        strategy.prepareUpdate(initial, store.takeChangedKeys());
        final controller = tree.DirectoryTreeController(
          data: initial,
          flattenStrategy: strategy,
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
        );
        controller.expansions.expandAll([dir]);
        final stable = controller.visibleNodes[100];
        var elapsed = 0;
        for (var batch = 0; batch < updates; batch++) {
          final watch = Stopwatch()..start();
          for (var i = 0; i < perUpdate; i++) {
            final id = '$dir/file-${39999 - i - batch * 3}.dart';
            store.put(id, seed[id]!.copyWith(name: 'batch-$batch-$i'));
          }
          final next = _data(store.snapshot());
          strategy.prepareUpdate(next, store.takeChangedKeys());
          controller.rebuild(next);
          // Read by known row position, deliberately do not request the
          // full ID index until the complete measurement is finished.
          final row = controller.visibleNodes[40000 - batch * 3];
          watch.stop();
          elapsed += watch.elapsedMicroseconds;
          expect(row.name, 'batch-$batch-0');
          expect(controller.visibleNodes[100], same(stable));
        }
        final rows = controller.visibleNodes;
        final fields = rows.map(_fields).toList();
        for (var i = 0; i < rows.length; i += 337) {
          expect(controller.indexOfNode(rows[i].id), i);
        }
        controller.dispose();
        return (elapsed: elapsed, rows: fields);
      }

      double median(List<int> samples) {
        samples.sort();
        return samples[samples.length ~/ 2] / 1000;
      }

      final reference = run(false);
      expect(run(true).rows, reference.rows);
      final before = <int>[];
      final after = <int>[];
      for (var sample = 0; sample < 7; sample++) {
        for (final cold in sample.isEven ? [false, true] : [true, false]) {
          final measured = run(cold);
          expect(measured.rows, reference.rows);
          (cold ? after : before).add(measured.elapsed);
        }
      }
      final oldMs = median(before);
      final newMs = median(after);
      // ignore: avoid_print
      print(
        'Explorer cold same-order nodes=${seed.length} updates=$updates edits_per_update=$perUpdate old_ms=${oldMs.toStringAsFixed(3)} new_ms=${newMs.toStringAsFixed(3)} speedup=${(oldMs / newMs).toStringAsFixed(2)}x',
      );
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'benchmark warm indexed same-order metadata publications',
    () {
      final seed = _fixture(1, 40000);
      const dir = 'dir-0';
      const updates = 12;
      const perUpdate = 24;
      ({int elapsed, List<Object> rows}) run(bool indexed, bool spliced) {
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        final strategy = WorkspaceExplorerFlattenStrategy(
          indexedSameOrder: indexed,
        );
        final initial = _data(store.snapshot());
        strategy.prepareUpdate(initial, store.takeChangedKeys());
        final controller = tree.DirectoryTreeController(
          data: initial,
          flattenStrategy: strategy,
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
        );
        controller.expansions.expandAll([dir]);
        expect(controller.indexOfNode('$dir/file-0.dart'), 1);
        if (spliced) {
          const added = '$dir/inserted';
          store.put(added, _node(added, dir));
          store.put(
            dir,
            seed[dir]!.copyWith(childIds: [added, ...seed[dir]!.childIds]),
          );
          final next = _data(store.snapshot());
          strategy.prepareUpdate(next, store.takeChangedKeys());
          controller.rebuild(next);
          expect(controller.indexOfNode(added), 1);
        }
        final stable = controller.visibleNodes[100];
        var elapsed = 0;
        for (var batch = 0; batch < updates; batch++) {
          final watch = Stopwatch()..start();
          for (var i = 0; i < perUpdate; i++) {
            final id = '$dir/file-${39999 - i - batch * 3}.dart';
            store.put(id, seed[id]!.copyWith(name: 'batch-$batch-$i'));
          }
          final next = _data(store.snapshot());
          strategy.prepareUpdate(next, store.takeChangedKeys());
          controller.rebuild(next);
          final index = controller.indexOfNode(
            '$dir/file-${39999 - batch * 3}.dart',
          );
          final row = controller.visibleNodes[index];
          watch.stop();
          elapsed += watch.elapsedMicroseconds;
          expect(index, 40000 - batch * 3 + (spliced ? 1 : 0));
          expect(row.name, 'batch-$batch-0');
          expect(controller.visibleNodes[100], same(stable));
        }
        final rows = controller.visibleNodes.map(_fields).toList();
        controller.dispose();
        return (elapsed: elapsed, rows: rows);
      }

      double median(List<int> samples) {
        samples.sort();
        return samples[samples.length ~/ 2] / 1000;
      }

      for (final spliced in [false, true]) {
        final reference = run(false, spliced);
        final warm = run(true, spliced);
        expect(warm.rows, reference.rows);
        final before = <int>[];
        final after = <int>[];
        for (var sample = 0; sample < 7; sample++) {
          for (final indexed in sample.isEven ? [false, true] : [true, false]) {
            final measured = run(indexed, spliced);
            expect(measured.rows, reference.rows);
            (indexed ? after : before).add(measured.elapsed);
          }
        }
        final oldMs = median(before);
        final newMs = median(after);
        // ignore: avoid_print
        print(
          'Explorer same-order metadata spliced=$spliced nodes=${seed.length} updates=$updates edits_per_update=$perUpdate old_ms=${oldMs.toStringAsFixed(3)} new_ms=${newMs.toStringAsFixed(3)} speedup=${(oldMs / newMs).toStringAsFixed(2)}x',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'benchmark batched wide parent membership validation',
    () {
      final seed = _fixture(1, 40000);
      const dir = 'dir-0';
      const updates = 12;
      ({int elapsed, List<Object> rows}) run(bool batched, bool expanded) {
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        final strategy = WorkspaceExplorerFlattenStrategy(
          batchParentValidation: batched,
        );
        final initial = _data(store.snapshot());
        strategy.prepareUpdate(initial, store.takeChangedKeys());
        final controller = tree.DirectoryTreeController(
          data: initial,
          flattenStrategy: strategy,
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
        );
        if (expanded) controller.expansions.expandAll([dir]);
        final initialRows = controller.visibleNodes;
        final perUpdate = expanded ? 24 : 120;
        var elapsed = 0;
        for (var batch = 0; batch < updates; batch++) {
          final watch = Stopwatch()..start();
          for (var i = 0; i < perUpdate; i++) {
            final id = '$dir/file-${39999 - i - batch * 3}.dart';
            store.put(id, seed[id]!.copyWith(name: 'batch-$batch-$i'));
          }
          final next = _data(store.snapshot());
          strategy.prepareUpdate(next, store.takeChangedKeys());
          controller.rebuild(next);
          final index = controller.indexOfNode(
            '$dir/file-${39999 - batch * 3}.dart',
          );
          watch.stop();
          elapsed += watch.elapsedMicroseconds;
          expect(index, expanded ? 40000 - batch * 3 : -1);
          if (!expanded) expect(controller.visibleNodes, same(initialRows));
        }
        final rows = controller.visibleNodes.map(_fields).toList();
        controller.dispose();
        return (elapsed: elapsed, rows: rows);
      }

      double median(List<int> samples) {
        samples.sort();
        return samples[samples.length ~/ 2] / 1000;
      }

      for (final expanded in [false, true]) {
        final reference = run(false, expanded);
        final warm = run(true, expanded);
        expect(warm.rows, reference.rows);
        final before = <int>[];
        final after = <int>[];
        for (var sample = 0; sample < 7; sample++) {
          for (final batched in sample.isEven ? [false, true] : [true, false]) {
            final measured = run(batched, expanded);
            expect(measured.rows, reference.rows);
            (batched ? after : before).add(measured.elapsed);
          }
        }
        final oldMs = median(before);
        final newMs = median(after);
        // ignore: avoid_print
        print(
          'Explorer batched parent validation expanded=$expanded nodes=${seed.length} updates=$updates edits_per_update=${expanded ? 24 : 120} old_ms=${oldMs.toStringAsFixed(3)} new_ms=${newMs.toStringAsFixed(3)} speedup=${(oldMs / newMs).toStringAsFixed(2)}x',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'benchmark separated wide direct-file edit batches',
    () {
      final seed = _fixture(1, 40000);
      const dir = 'dir-0';
      const updates = 12;
      ({int elapsed, List<Object> rows, int reused}) run(
        bool multi,
        bool equalLength,
      ) {
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        final strategy = WorkspaceExplorerFlattenStrategy(
          multiFileSplices: multi,
        );
        final initial = _data(store.snapshot());
        strategy.prepareUpdate(initial, store.takeChangedKeys());
        final controller = tree.DirectoryTreeController(
          data: initial,
          flattenStrategy: strategy,
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
        );
        controller.expansions.expandAll([dir]);
        var elapsed = 0;
        var reused = 0;
        var children = List<String>.of(seed[dir]!.childIds);
        const distant = 'dir-0/file-39999.dart';
        for (var i = 0; i < updates; i++) {
          final oldStable = controller.visibleNodes.last;
          final first = '$dir/insert-a-$i';
          final second = '$dir/insert-b-$i';
          final a = 100 + i * 13;
          final b = 22000 + i * 11;
          final watch = Stopwatch()..start();
          children = List<String>.of(children);
          children.insert(a, first);
          store.put(first, _node(first, dir));
          final removed = children.removeAt(10000 + i * 17);
          store.remove(removed);
          children.insert(b, second);
          store.put(second, _node(second, dir));
          if (equalLength) {
            store.remove(children.removeAt(34000 + i * 7));
          }
          final metadata = children[18000 + i];
          store.put(metadata, _node(metadata, dir, name: 'updated-$i'));
          store.put(dir, seed[dir]!.copyWith(childIds: children));
          final next = _data(store.snapshot());
          strategy.prepareUpdate(next, store.takeChangedKeys());
          controller.rebuild(next);
          final firstIndex = controller.indexOfNode(first);
          final secondIndex = controller.indexOfNode(second);
          final removedIndex = controller.indexOfNode(removed);
          final metadataIndex = controller.indexOfNode(metadata);
          final stableIndex = controller.indexOfNode(distant);
          final row = controller.visibleNodes[stableIndex];
          watch.stop();
          elapsed += watch.elapsedMicroseconds;
          expect(firstIndex, a + 1);
          expect(secondIndex, b + 1);
          expect(removedIndex, -1);
          expect(metadataIndex, 18001 + i);
          expect(controller.visibleNodes[metadataIndex].name, 'updated-$i');
          expect(stableIndex, controller.visibleNodes.length - 1);
          expect(row.id, distant);
          if (identical(oldStable, row)) reused++;
        }
        final rows = controller.visibleNodes.map(_fields).toList();
        controller.dispose();
        return (elapsed: elapsed, rows: rows, reused: reused);
      }

      double median(List<int> samples) {
        samples.sort();
        return samples[samples.length ~/ 2] / 1000;
      }

      for (final equalLength in [true, false]) {
        final reference = run(false, equalLength);
        final warm = run(true, equalLength);
        expect(warm.rows, reference.rows);
        expect(warm.reused, updates);
        final before = <int>[];
        final after = <int>[];
        for (var sample = 0; sample < 7; sample++) {
          for (final multi in sample.isEven ? [false, true] : [true, false]) {
            final measured = run(multi, equalLength);
            expect(measured.rows, reference.rows);
            expect(measured.reused, multi ? updates : 0);
            (multi ? after : before).add(measured.elapsed);
          }
        }
        final oldMs = median(before);
        final newMs = median(after);
        // ignore: avoid_print
        print(
          'Explorer separated splices equal_length=$equalLength nodes=${seed.length} final_visible=${reference.rows.length} updates=$updates old_ms=${oldMs.toStringAsFixed(3)} new_ms=${newMs.toStringAsFixed(3)} speedup=${(oldMs / newMs).toStringAsFixed(2)}x',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'benchmark wide direct-file length-changing splices',
    () {
      final seed = _fixture(1, 40000);
      const dir = 'dir-0';
      const updates = 12;

      ({int elapsed, List<Object> rows, int reused}) run(bool splice) {
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        final strategy = WorkspaceExplorerFlattenStrategy(
          wideFileSplices: splice,
        );
        final initial = _data(store.snapshot());
        strategy.prepareUpdate(initial, store.takeChangedKeys());
        final controller = tree.DirectoryTreeController(
          data: initial,
          flattenStrategy: strategy,
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
        );
        controller.expansions.expandAll([dir]);
        var elapsed = 0;
        var reused = 0;
        var children = List<String>.of(seed[dir]!.childIds);
        const distant = 'dir-0/file-39999.dart';
        for (var i = 0; i < updates; i++) {
          final oldStable = controller.visibleNodes.last;
          final at = i * 1700 + 300;
          final watch = Stopwatch()..start();
          children = List<String>.of(children);
          final id = i.isEven ? '$dir/inserted-$i.dart' : children[at];
          if (i.isEven) {
            children.insert(at, id);
            store.put(id, _node(id, dir));
          } else {
            children.removeAt(at);
            store.remove(id);
          }
          store.put(dir, seed[dir]!.copyWith(childIds: children));
          final next = _data(store.snapshot());
          strategy.prepareUpdate(next, store.takeChangedKeys());
          controller.rebuild(next);
          final index = controller.indexOfNode(id);
          final stableIndex = controller.indexOfNode(distant);
          final row = controller.visibleNodes[stableIndex];
          watch.stop();
          elapsed += watch.elapsedMicroseconds;
          expect(index, i.isEven ? at + 1 : -1);
          expect(stableIndex, controller.visibleNodes.length - 1);
          expect(row.id, distant);
          if (identical(oldStable, row)) reused++;
        }
        final rows = controller.visibleNodes.map(_fields).toList();
        controller.dispose();
        return (elapsed: elapsed, rows: rows, reused: reused);
      }

      final reference = run(false);
      final warm = run(true);
      expect(warm.rows, reference.rows);
      expect(warm.reused, updates);
      final before = <int>[];
      final after = <int>[];
      for (var sample = 0; sample < 7; sample++) {
        for (final splice in sample.isEven ? [false, true] : [true, false]) {
          final measured = run(splice);
          expect(measured.rows, reference.rows);
          expect(measured.reused, splice ? updates : 0);
          (splice ? after : before).add(measured.elapsed);
        }
      }
      before.sort();
      after.sort();
      final oldMs = before[3] / 1000;
      final newMs = after[3] / 1000;
      // ignore: avoid_print
      print(
        'Explorer wide splices nodes=${seed.length} final_visible=${reference.rows.length} updates=$updates old_ms=${oldMs.toStringAsFixed(3)} new_ms=${newMs.toStringAsFixed(3)} speedup=${(oldMs / newMs).toStringAsFixed(2)}x',
      );
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'benchmark nested branches and wide direct-file overlays',
    () {
      const updates = 12;

      ({int elapsed, List<Object> rows, int reusedRows}) run(
        Map<String, tree.TreeNode> seed,
        bool nested,
        bool wide,
      ) {
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        final strategy = WorkspaceExplorerFlattenStrategy(
          nestedBranches: nested,
        );
        final initial = _data(store.snapshot());
        strategy.prepareUpdate(initial, store.takeChangedKeys());
        final controller = tree.DirectoryTreeController(
          data: initial,
          flattenStrategy: strategy,
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
        );
        final dirs = wide ? ['dir-0'] : seed['inner']!.childIds;
        controller.expansions.expandAll(
          wide ? dirs : ['outer', 'inner', ...dirs],
        );
        var elapsed = 0;
        var reusedRows = 0;
        for (var i = 0; i < updates; i++) {
          final dir = dirs[i % dirs.length];
          final oldId = '$dir/file-$i.dart';
          final newId = '$dir/replaced-$i.dart';
          final parent = store.snapshot()[dir]!;
          final oldStable = controller.visibleNodes.last;
          final watch = Stopwatch()..start();
          store.remove(oldId);
          store.put(newId, _node(newId, dir));
          store.put(
            dir,
            parent.copyWith(
              childIds: [
                for (final id in parent.childIds) id == oldId ? newId : id,
              ],
            ),
          );
          final next = _data(store.snapshot());
          strategy.prepareUpdate(next, store.takeChangedKeys());
          controller.rebuild(next);
          final index = controller.indexOfNode(newId);
          final removedIndex = controller.indexOfNode(oldId);
          final lastIndex = controller.indexOfNode(oldStable.id);
          final found = controller.visibleNodes[index];
          watch.stop();
          elapsed += watch.elapsedMicroseconds;
          expect(found.id, newId);
          expect(removedIndex, -1);
          expect(lastIndex, controller.visibleNodes.length - 1);
          if (identical(controller.visibleNodes.last, oldStable)) reusedRows++;
        }
        final rows = controller.visibleNodes.map(_fields).toList();
        controller.dispose();
        return (elapsed: elapsed, rows: rows, reusedRows: reusedRows);
      }

      double median(List<int> samples) {
        samples.sort();
        return samples[samples.length ~/ 2] / 1000;
      }

      for (final wide in [false, true]) {
        final seed = wide ? _fixture(1, 40000) : _nestedFixture(200, 200);
        final reference = run(seed, false, wide);
        final warm = run(seed, true, wide);
        expect(warm.rows, reference.rows);
        expect(warm.reusedRows, updates);
        final old = <int>[];
        final optimized = <int>[];
        for (var sample = 0; sample < 7; sample++) {
          for (final nested in sample.isEven ? [false, true] : [true, false]) {
            final measured = run(seed, nested, wide);
            expect(measured.rows, reference.rows);
            expect(measured.reusedRows, nested ? updates : 0);
            (nested ? optimized : old).add(measured.elapsed);
          }
        }
        final oldMs = median(old);
        final newMs = median(optimized);
        // ignore: avoid_print
        print(
          'Explorer nested/wide publication shape=${wide ? 'wide-direct-files' : 'nested-single-root'} nodes=${seed.length} visible=${reference.rows.length} updates=$updates old_ms=${oldMs.toStringAsFixed(3)} new_ms=${newMs.toStringAsFixed(3)} speedup=${(oldMs / newMs).toStringAsFixed(2)}x',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'benchmark segmented visible list publication and lookups',
    () {
      final seed = _fixture(200, 200);
      final dirs = seed[_root]!.childIds;
      const updates = 12;

      ({int elapsed, List<Object> rows}) run(bool segmented, int expanded) {
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        final strategy = WorkspaceExplorerFlattenStrategy(
          segmentedRows: segmented,
        );
        final initial = _data(store.snapshot());
        strategy.prepareUpdate(initial, store.takeChangedKeys());
        final controller = tree.DirectoryTreeController(
          data: initial,
          flattenStrategy: strategy,
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
          selection: tree.SelectionController(mode: tree.SelectionMode.multi),
        );
        controller.expansions.expandAll(dirs.take(expanded));
        var elapsed = 0;
        for (var i = 0; i < updates; i++) {
          final dir = dirs[i % expanded];
          final oldId = '$dir/file-$i.dart';
          final newId = '$dir/renamed-$i.dart';
          final parent = store.snapshot()[dir]!;
          final watch = Stopwatch()..start();
          store.remove(oldId);
          store.put(newId, _node(newId, dir));
          store.put(
            dir,
            parent.copyWith(
              childIds: [
                for (final id in parent.childIds) id == oldId ? newId : id,
              ],
            ),
          );
          final next = _data(store.snapshot());
          strategy.prepareUpdate(next, store.takeChangedKeys());
          controller.rebuild(next);
          final newIndex = controller.indexOfNode(newId);
          final oldIndex = controller.indexOfNode(oldId);
          final distant = controller.indexOfNode(
            '${dirs[expanded - 1]}/file-199.dart',
          );
          final missing = controller.indexOfNode('unknown');
          final selected = controller.visibleNodes[newIndex];
          watch.stop();
          elapsed += watch.elapsedMicroseconds;
          expect(newIndex, (i % expanded) * 201 + i + 1);
          expect(oldIndex, -1);
          expect(distant, expanded * 201 - 1);
          expect(missing, -1);
          expect(selected.id, newId);
        }
        final rows = controller.visibleNodes.map(_fields).toList();
        controller.dispose();
        return (elapsed: elapsed, rows: rows);
      }

      double median(List<int> samples) {
        samples.sort();
        return samples[samples.length ~/ 2] / 1000;
      }

      for (final expanded in [5, 200]) {
        final reference = run(false, expanded);
        final warm = run(true, expanded);
        expect(warm.rows, reference.rows);
        final before = <int>[];
        final after = <int>[];
        for (var sample = 0; sample < 7; sample++) {
          for (final segmented
              in sample.isEven ? [false, true] : [true, false]) {
            final measured = run(segmented, expanded);
            expect(measured.rows, reference.rows);
            (segmented ? after : before).add(measured.elapsed);
          }
        }
        final oldMs = median(before);
        final newMs = median(after);
        // ignore: avoid_print
        print(
          'Explorer segmented publication expanded=$expanded nodes=${seed.length} visible=${reference.rows.length} updates=$updates old_ms=${oldMs.toStringAsFixed(3)} new_ms=${newMs.toStringAsFixed(3)} speedup=${(oldMs / newMs).toStringAsFixed(2)}x',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'benchmark incremental visible branch publication',
    () {
      final seed = _fixture(200, 200);
      final dirs = seed[_root]!.childIds;
      const updates = 12;

      ({int elapsed, List<Object> rows, int reusedRows}) run(
        bool optimized,
        int expanded,
      ) {
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        final strategy = WorkspaceExplorerFlattenStrategy();
        final initial = _data(store.snapshot());
        strategy.prepareUpdate(initial, store.takeChangedKeys());
        final controller = tree.DirectoryTreeController(
          data: initial,
          flattenStrategy: optimized ? strategy : const _ReferenceFlatten(),
          immutableVisibleRows: optimized,
          lazyLookupIndexes: true,
        );
        controller.expansions.expandAll(dirs.take(expanded));
        var elapsed = 0;
        var reusedRows = 0;
        for (var i = 0; i < updates; i++) {
          final dir = dirs[i % expanded];
          final oldId = '$dir/file-$i.dart';
          final newId = '$dir/renamed-$i.dart';
          final parent = store.snapshot()[dir]!;
          final oldStable = controller.visibleNodes.last;
          final watch = Stopwatch()..start();
          store.remove(oldId);
          store.put(newId, _node(newId, dir));
          store.put(
            dir,
            parent.copyWith(
              childIds: [
                for (final id in parent.childIds) id == oldId ? newId : id,
              ],
            ),
          );
          final next = _data(store.snapshot());
          strategy.prepareUpdate(next, store.takeChangedKeys());
          controller.rebuild(next);
          watch.stop();
          elapsed += watch.elapsedMicroseconds;
          if (identical(controller.visibleNodes.last, oldStable)) reusedRows++;
        }
        final rows = controller.visibleNodes.map(_fields).toList();
        controller.dispose();
        return (elapsed: elapsed, rows: rows, reusedRows: reusedRows);
      }

      double median(List<int> samples) {
        samples.sort();
        return samples[samples.length ~/ 2] / 1000;
      }

      for (final expanded in [5, 200]) {
        final reference = run(false, expanded);
        final warm = run(true, expanded);
        expect(warm.rows, reference.rows);
        final old = <int>[];
        final next = <int>[];
        for (var sample = 0; sample < 7; sample++) {
          for (final optimized
              in sample.isEven ? [false, true] : [true, false]) {
            final measured = run(optimized, expanded);
            expect(measured.rows, reference.rows);
            expect(measured.reusedRows, optimized ? updates : 0);
            (optimized ? next : old).add(measured.elapsed);
          }
        }
        final oldMs = median(old);
        final newMs = median(next);
        // ignore: avoid_print
        print(
          'Explorer branch flatten expanded=$expanded nodes=${seed.length} visible=${reference.rows.length} updates=$updates old_ms=${oldMs.toStringAsFixed(3)} new_ms=${newMs.toStringAsFixed(3)} speedup=${(oldMs / newMs).toStringAsFixed(2)}x',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  test(
    'wide mixed root reuses unaffected blocks across metadata and expansion',
    () {
      final seed = _wideRootFixture(2600);
      final children = List<String>.of(seed[_root]!.childIds);
      for (final at in [1, 130, 1300]) {
        final folder = 'folder-$at';
        final leaf = '$folder/leaf';
        children.insert(at, folder);
        seed[folder] = _node(folder, _root, children: [leaf]);
        seed[leaf] = _node(leaf, folder);
      }
      seed[_root] = _node(_root, '', children: children);
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      harness.check();
      final controller = harness.controller;
      final original = controller.visibleNodes;
      expect(original, isA<tree.IndexedVisibleRows>());
      final stable = original.last;
      harness.select(stable.id);
      harness.expand(['folder-1', 'folder-130']);
      expect(controller.visibleNodes.last, same(stable));
      expect(controller.indexOfNode('folder-1/leaf'), 2);
      expect(controller.indexOfNode('folder-1300/leaf'), -1);
      expect(controller.indexOfNode(_root), -1);

      harness.store.put(
        'folder-1/leaf',
        _node('folder-1/leaf', 'folder-1', name: 'updated leaf'),
      );
      harness.store.put(
        'file-129.dart',
        _node('file-129.dart', _root, name: 'updated file'),
      );
      harness.publish();
      expect(controller.visibleNodes[2].name, 'updated leaf');
      expect(controller.visibleNodes.last, same(stable));
      expect(original[1].id, 'folder-1');
      expect(original.length, children.length);
      harness.collapse('folder-1');
      expect(controller.indexOfNode('folder-1/leaf'), -1);
      expect(controller.visibleNodes.last, same(stable));

      // Hidden descendant updates must not publish different visible rows.
      final beforeHidden = controller.visibleNodes;
      harness.store.put(
        'folder-1/leaf',
        _node('folder-1/leaf', 'folder-1', name: 'hidden edit'),
      );
      harness.publish();
      expect(controller.visibleNodes, same(beforeHidden));
      harness.expand(['folder-1']);
      expect(controller.visibleNodes[2].name, 'hidden edit');
      harness.filter('hidden edit');
      harness.filter('');
      harness.check();
    },
  );

  test(
    'wide mixed root supports separated structural edits and cross-root moves',
    () {
      final seed = _wideRootFixture(2700);
      final children = List<String>.of(seed[_root]!.childIds);
      const folder = 'folder';
      const leaf = 'leaf';
      children.insert(200, folder);
      seed[folder] = _node(folder, _root, children: [leaf]);
      seed[leaf] = _node(leaf, folder);
      seed[_root] = _node(_root, '', children: List.of(children));
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      harness.expand([folder]);
      final controller = harness.controller;
      final initial = controller.visibleNodes;
      final stable = initial.last;
      const inserted = 'inserted';
      final removed = children.removeAt(100);
      children.insert(5, inserted);
      children.insert(1800, leaf);
      harness.store.remove(removed);
      harness.store.put(inserted, _node(inserted, _root));
      harness.store.put(leaf, _node(leaf, _root));
      harness.store.put(folder, _node(folder, _root, children: []));
      harness.store.put(_root, _node(_root, '', children: List.of(children)));
      harness.publish();
      expect(controller.indexOfNode(removed), -1);
      expect(controller.indexOfNode(leaf), 1800);
      expect(controller.visibleNodes[1800].depth, 0);
      expect(controller.visibleNodes.last, same(stable));
      expect(initial[201].id, leaf);
      expect(initial[201].depth, 1);

      children.remove(leaf);
      harness.store.put(leaf, _node(leaf, folder));
      harness.store.put(folder, _node(folder, _root, children: [leaf]));
      harness.store.put(_root, _node(_root, '', children: List.of(children)));
      harness.publish();
      harness.expand([folder]);
      expect(controller.visibleNodes[controller.indexOfNode(leaf)].depth, 1);
      expect(controller.visibleNodes.last, same(stable));

      // Conversion from folder to leaf retains authoritative row type.
      harness.store.remove(leaf);
      harness.store.put(folder, _node(folder, _root));
      harness.publish();
      expect(controller.indexOfNode(leaf), -1);
      expect(
        controller.visibleNodes[controller.indexOfNode(folder)].type,
        tree.NodeType.file,
      );
      expect(controller.visibleNodes.last, same(stable));
    },
  );

  test(
    'benchmark wide mixed root metadata and expansion publications',
    () {
      final seed = _wideRootFixture(40000);
      final ids = List<String>.of(seed[_root]!.childIds);
      final folders = <String>[];
      for (var i = 0; i < 16; i++) {
        final folder = 'mixed-$i';
        final leaves = [for (var j = 0; j < 24; j++) '$folder/leaf-$j'];
        ids.insert(i * 2300, folder);
        folders.add(folder);
        seed[folder] = _node(folder, _root, children: leaves);
        for (final id in leaves) {
          seed[id] = _node(id, folder);
        }
      }
      seed[_root] = _node(_root, '', children: ids);
      ({int elapsed, List<Object> rows}) run(bool enabled) {
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        final strategy = WorkspaceExplorerFlattenStrategy(
          wideMixedRoot: enabled,
        );
        final initial = _data(store.snapshot());
        strategy.prepareUpdate(initial, store.takeChangedKeys());
        final controller = tree.DirectoryTreeController(
          data: initial,
          flattenStrategy: strategy,
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
        );
        controller.expansions.expandAll(folders.take(8));
        final stable = controller.visibleNodes.last;
        var elapsed = 0;
        for (var batch = 0; batch < 12; batch++) {
          final watch = Stopwatch()..start();
          for (var i = 0; i < 24; i++) {
            final id = 'file-${38000 - batch * 30 - i}.dart';
            store.put(id, seed[id]!.copyWith(name: 'batch-$batch-$i'));
          }
          final leaf = '${folders[batch % 8]}/leaf-0';
          store.put(leaf, seed[leaf]!.copyWith(name: 'leaf-$batch'));
          final next = _data(store.snapshot());
          strategy.prepareUpdate(next, store.takeChangedKeys());
          controller.rebuild(next);
          if (batch.isEven) {
            controller.expansions.expandAll([folders[8]]);
          } else {
            controller.collapse(folders[8]);
          }
          final index = controller.indexOfNode(leaf);
          final lastIndex = controller.indexOfNode(stable.id);
          final row = controller.visibleNodes[index];
          watch.stop();
          elapsed += watch.elapsedMicroseconds;
          expect(row.name, 'leaf-$batch');
          expect(lastIndex, controller.visibleNodes.length - 1);
          if (enabled) expect(controller.visibleNodes.last, same(stable));
        }
        final rows = controller.visibleNodes.map(_fields).toList();
        controller.dispose();
        return (elapsed: elapsed, rows: rows);
      }

      final reference = run(false);
      final before = <int>[];
      final after = <int>[];
      for (var sample = 0; sample < 7; sample++) {
        for (final enabled in sample.isEven ? [false, true] : [true, false]) {
          final result = run(enabled);
          expect(result.rows, reference.rows);
          (enabled ? after : before).add(result.elapsed);
        }
      }
      before.sort();
      after.sort();
      final oldMs = before[3] / 1000;
      final newMs = after[3] / 1000;
      // ignore: avoid_print
      print(
        'Explorer wide mixed root nodes=${seed.length} old_ms=$oldMs new_ms=$newMs speedup=${oldMs / newMs}x',
      );
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  test(
    'wide mixed root sparse splices avoid visiting unchanged root nodes',
    () {
      final seed = _wideRootFixture(6000);
      final children = List<String>.of(seed[_root]!.childIds);
      const folder = 'folder';
      const leaf = 'folder/leaf';
      children.insert(3000, folder);
      seed[folder] = _node(folder, _root, children: [leaf]);
      seed[leaf] = _node(leaf, folder);
      seed[_root] = _node(_root, '', children: List.of(children));
      final next = Map<String, tree.TreeNode>.of(seed);
      final removed = [children.removeAt(150), children.removeAt(4500)];
      for (final id in removed) {
        next.remove(id);
      }
      children.insert(30, 'added-a');
      children.insert(2000, 'added-b');
      next['added-a'] = _node('added-a', _root);
      next['added-b'] = _node('added-b', _root);
      next[leaf] = _node(leaf, folder, name: 'updated');
      next[_root] = _node(_root, '', children: List.of(children));
      int run(bool splices) {
        final strategy = WorkspaceExplorerFlattenStrategy(
          mixedRootSplices: splices,
        );
        final initial = _data(Map.unmodifiable(seed));
        final before = strategy.flatten(data: initial, expandedIds: {folder});
        final counted = _CountedRootNodes(Map.unmodifiable(next));
        final data = _data(counted);
        strategy.prepareUpdate(data, {
          _root,
          ...removed,
          'added-a',
          'added-b',
          leaf,
        });
        final after = strategy.flatten(data: data, expandedIds: {folder});
        final reads = counted.reads;
        _expectRows(
          after,
          const _ReferenceFlatten().flatten(data: data, expandedIds: {folder}),
        );
        expect(after.last, same(before.last));
        expect(after, isA<tree.IndexedVisibleRows>());
        final indexed = after as tree.IndexedVisibleRows;
        for (var i = 0; i < after.length; i++) {
          expect(indexed.indexOfVisibleNode(after[i].id, data), i);
        }
        for (final id in removed) {
          expect(indexed.indexOfVisibleNode(id, data), -1);
        }
        expect(indexed.indexOfVisibleNode(_root, data), -1);
        expect(before.length, after.length);
        expect(before[150].id, removed.first);
        expect(indexed.getRange(127, 133).toList(), after.sublist(127, 133));
        return reads;
      }

      final baseline = run(false);
      final optimized = run(true);
      expect(baseline, greaterThan(6000));
      expect(optimized, lessThan(1400));
      expect(optimized, lessThan(baseline ~/ 4));
    },
  );

  test(
    'wide mixed root splices compact, reject duplicate order and reinsert IDs',
    () {
      final seed = _wideRootFixture(2600);
      final children = List<String>.of(seed[_root]!.childIds);
      const folder = 'folder';
      const leaf = 'folder/leaf';
      children.insert(900, folder);
      seed[folder] = _node(folder, _root, children: [leaf]);
      seed[leaf] = _node(leaf, folder);
      seed[_root] = _node(_root, '', children: List.of(children));
      final harness = _Harness(seed);
      addTearDown(harness.dispose);
      harness.expand([folder]);
      final initial =
          harness.controller.visibleNodes as tree.IndexedVisibleRows;
      final originalData = harness.data;
      final stable = initial.last;
      String? removed;
      for (var batch = 0; batch < 48; batch++) {
        final id = removed ?? 'insert-first';
        final at = 3 + (batch * 149) % 2400;
        removed = children.removeAt(at);
        expect(removed, isNot(folder));
        harness.store.remove(removed);
        children.insert(at, id);
        harness.store.put(id, _node(id, _root));
        harness.store.put(_root, _node(_root, '', children: List.of(children)));
        harness.publish();
        expect(harness.controller.indexOfNode(removed), -1);
        expect(harness.controller.indexOfNode(id), greaterThanOrEqualTo(0));
        expect(harness.controller.visibleNodes.last, same(stable));
        if (batch % 7 == 0) {
          harness.collapse(folder);
          harness.expand([folder]);
        }
      }
      // A reorder outside the sparse plan falls back to a fresh layout.
      final first = children.removeAt(0);
      children.insert(2000, first);
      harness.store.put(_root, _node(_root, '', children: List.of(children)));
      harness.publish();
      expect(harness.controller.indexOfNode(first), greaterThan(1900));
      expect(initial.indexOfVisibleNode('file-0.dart', originalData), 0);
      expect(initial.last, same(stable));

      // A malformed duplicate never gets admitted to the indexed layout.
      final malformed = Map<String, tree.TreeNode>.of(harness.data.nodes);
      malformed[_root] = _node(
        _root,
        '',
        children: [...children, children.first],
      );
      final data = _data(Map.unmodifiable(malformed));
      harness.strategy.prepareUpdate(data, {_root});
      final rows = harness.strategy.flatten(data: data, expandedIds: {folder});
      expect(rows, isNot(isA<tree.IndexedVisibleRows>()));
      _expectRows(
        rows,
        const _ReferenceFlatten().flatten(data: data, expandedIds: {folder}),
      );
      harness.strategy.prepareUpdate(harness.data, null);
      _expectRows(
        harness.strategy.flatten(data: harness.data, expandedIds: {folder}),
        harness.reference.visibleNodes,
      );
    },
  );

  test(
    'benchmark wide mixed root separated structural publications',
    () {
      final seed = _wideRootFixture(40000);
      final initialIds = List<String>.of(seed[_root]!.childIds);
      final folders = <String>[];
      for (var i = 0; i < 16; i++) {
        final folder = 'structural-$i';
        final leaves = [for (var j = 0; j < 24; j++) '$folder/leaf-$j'];
        initialIds.insert(i * 2300, folder);
        folders.add(folder);
        seed[folder] = _node(folder, _root, children: leaves);
        for (final id in leaves) {
          seed[id] = _node(id, folder);
        }
      }
      seed[_root] = _node(_root, '', children: List.of(initialIds));
      ({int elapsed, List<Object> rows}) run(bool splices) {
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        final strategy = WorkspaceExplorerFlattenStrategy(
          mixedRootSplices: splices,
        );
        final initial = _data(store.snapshot());
        strategy.prepareUpdate(initial, store.takeChangedKeys());
        final controller = tree.DirectoryTreeController(
          data: initial,
          flattenStrategy: strategy,
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
        );
        controller.expansions.expandAll(folders.take(8));
        final stable = controller.visibleNodes.last;
        var children = List<String>.of(initialIds);
        var elapsed = 0;
        for (var batch = 0; batch < 12; batch++) {
          final watch = Stopwatch()..start();
          children = List<String>.of(children);
          final removedA = children.removeAt(10000 + batch * 3);
          final removedB = children.removeAt(34000 + batch * 5);
          final addedA = 'new-a-$batch';
          final addedB = 'new-b-$batch';
          children.insert(100 + batch * 7, addedA);
          children.insert(22000 + batch * 11, addedB);
          store.remove(removedA);
          store.remove(removedB);
          store.put(addedA, _node(addedA, _root));
          store.put(addedB, _node(addedB, _root));
          store.put(_root, seed[_root]!.copyWith(childIds: children));
          final leaf = '${folders[batch % 8]}/leaf-0';
          store.put(leaf, seed[leaf]!.copyWith(name: 'leaf-$batch'));
          final data = _data(store.snapshot());
          strategy.prepareUpdate(data, store.takeChangedKeys());
          controller.rebuild(data);
          if (batch.isEven) {
            controller.expansions.expandAll([folders[8]]);
          } else {
            controller.collapse(folders[8]);
          }
          final a = controller.indexOfNode(addedA);
          final b = controller.indexOfNode(addedB);
          final removedIndex = controller.indexOfNode(removedA);
          final removedIndexB = controller.indexOfNode(removedB);
          final leafIndex = controller.indexOfNode(leaf);
          final stableIndex = controller.indexOfNode(stable.id);
          final rowA = controller.visibleNodes[a];
          final rowB = controller.visibleNodes[b];
          final leafRow = controller.visibleNodes[leafIndex];
          watch.stop();
          elapsed += watch.elapsedMicroseconds;
          expect(rowA.id, addedA);
          expect(rowB.id, addedB);
          expect(leafRow.name, 'leaf-$batch');
          expect(removedIndex, -1);
          expect(removedIndexB, -1);
          expect(stableIndex, controller.visibleNodes.length - 1);
          expect(controller.visibleNodes.last, same(stable));
        }
        final rows = controller.visibleNodes.map(_fields).toList();
        controller.dispose();
        return (elapsed: elapsed, rows: rows);
      }

      final reference = run(false);
      final before = <int>[];
      final after = <int>[];
      for (var sample = 0; sample < 7; sample++) {
        for (final splices in sample.isEven ? [false, true] : [true, false]) {
          final measured = run(splices);
          expect(measured.rows, reference.rows);
          (splices ? after : before).add(measured.elapsed);
        }
      }
      before.sort();
      after.sort();
      final oldMs = before[3] / 1000;
      final newMs = after[3] / 1000;
      // ignore: avoid_print
      print(
        'Explorer mixed root structural nodes=${seed.length} old_ms=$oldMs new_ms=$newMs speedup=${oldMs / newMs}x',
      );
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  test('wide nested mixed directory validates sparse metadata without rescanning children', () {
    final seed = _wideRootFixture(6000);
    final ids = List<String>.of(seed[_root]!.childIds);
    const folder = 'wide-dir';
    const child = 'child-folder';
    const leaf = 'child-folder/leaf';
    ids.insert(1600, child);
    final countedIds = _CountedChildIds(ids);
    for (final id in seed[_root]!.childIds) {
      seed[id] = _node(id, folder);
    }
    seed[_root] = _node(_root, '', children: ['wrapper']);
    seed['wrapper'] = _node('wrapper', _root, children: [folder]);
    seed[folder] = _node(folder, 'wrapper', children: countedIds);
    seed[child] = _node(child, folder, children: [leaf]);
    seed[leaf] = _node(leaf, child);
    final expanded = {'wrapper', folder, child};
    final next = Map<String, tree.TreeNode>.of(seed);
    next[leaf] = _node(leaf, child, name: 'edited leaf');
    next['file-5900.dart'] = _node(
      'file-5900.dart',
      folder,
      name: 'edited file',
    );
    next[folder] = _node(
      folder,
      'wrapper',
      children: countedIds,
      name: 'renamed folder',
    );

    ({int children, int nodes}) run(bool optimized) {
      final strategy = WorkspaceExplorerFlattenStrategy(
        wideMixedBranches: optimized,
      );
      final initialData = _data(Map.unmodifiable(seed));
      final before = strategy.flatten(data: initialData, expandedIds: expanded);
      final stable = before[5000];
      final countedNodes = _CountedRootNodes(Map.unmodifiable(next));
      final data = _data(countedNodes);
      countedIds.reads = 0;
      countedIds.containsCalls = 0;
      strategy.prepareUpdate(data, {folder, leaf, 'file-5900.dart'});
      final after = strategy.flatten(data: data, expandedIds: expanded);
      final childReads = countedIds.reads;
      final nodeReads = countedNodes.reads;
      _expectRows(
        after,
        const _ReferenceFlatten().flatten(data: data, expandedIds: expanded),
      );
      expect(after[1].name, 'renamed folder');
      expect(before[1].name, folder);
      if (optimized) {
        expect(after[5000], same(stable));
        final indexed = after as tree.IndexedVisibleRows;
        for (var i = 0; i < after.length; i++) {
          expect(indexed.indexOfVisibleNode(after[i].id, data), i);
        }
        expect(
          indexed.getRange(0, 4).map(_fields).toList(),
          after.sublist(0, 4).map(_fields).toList(),
        );
        expect(indexed.indexOfVisibleNode(_root, data), -1);
        expect(before[5000], same(stable));
      }
      return (children: childReads, nodes: nodeReads);
    }

    final before = run(false);
    final after = run(true);
    expect(before.children, greaterThanOrEqualTo(6000));
    expect(after.children, lessThan(1000));
    expect(after.nodes, lessThan(before.nodes ~/ 4));
  });

  test('wide nested mixed directory splices across nested and root blocks', () {
    final seed = _wideRootFixture(2200);
    final rootIds = List<String>.of(seed[_root]!.childIds);
    const outer = 'outer';
    const wide = 'wide';
    const inner = 'wide-inner';
    const tiny = 'tiny';
    const leaf = 'tiny/leaf';
    final wideIds = [for (var i = 0; i < 2600; i++) 'wide-file-$i'];
    final innerIds = [for (var i = 0; i < 2300; i++) 'inner-file-$i'];
    for (final id in wideIds) {
      seed[id] = _node(id, wide);
    }
    for (final id in innerIds) {
      seed[id] = _node(id, inner);
    }
    rootIds.insert(400, outer);
    wideIds.insert(700, inner);
    innerIds.insert(100, tiny);
    seed[_root] = _node(_root, '', children: List.of(rootIds));
    seed[outer] = _node(outer, _root, children: [wide]);
    seed[wide] = _node(wide, outer, children: List.of(wideIds));
    seed[inner] = _node(inner, wide, children: List.of(innerIds));
    seed[tiny] = _node(tiny, inner, children: [leaf]);
    seed[leaf] = _node(leaf, tiny);
    final harness = _Harness(seed);
    addTearDown(harness.dispose);
    harness.expand([outer, wide, inner, tiny]);
    final controller = harness.controller;
    final initial = controller.visibleNodes;
    final initialData = harness.data;
    final stable = initial[controller.indexOfNode('inner-file-2200')];
    final originalHeaderIndex = controller.indexOfNode(inner);
    final originalLeafIndex = controller.indexOfNode(leaf);
    expect(initial[originalLeafIndex].depth, 4);
    harness.select(leaf);

    // Move between two wide nested layouts and the wide hidden root, and
    // combine separated deletions/insertions and a visible header update.
    const intoInner = 'wide-file-20';
    const intoRoot = 'inner-file-200';
    const intoWide = 'file-1100.dart';
    wideIds.remove(intoInner);
    innerIds.insert(1800, intoInner);
    innerIds.remove(intoRoot);
    rootIds.insert(1400, intoRoot);
    rootIds.remove(intoWide);
    wideIds.insert(1500, intoWide);
    final removed = wideIds.removeAt(400);
    wideIds.insert(2, 'new-wide');
    final removedInner = innerIds.removeAt(1200);
    innerIds.insert(5, 'new-inner');
    harness.store.remove(removed);
    harness.store.remove(removedInner);
    harness.store.put(intoInner, _node(intoInner, inner));
    harness.store.put(intoRoot, _node(intoRoot, _root));
    harness.store.put(intoWide, _node(intoWide, wide));
    harness.store.put('new-wide', _node('new-wide', wide));
    harness.store.put('new-inner', _node('new-inner', inner));
    harness.store.put(_root, _node(_root, '', children: List.of(rootIds)));
    harness.store.put(
      wide,
      _node(wide, outer, children: List.of(wideIds), name: 'wide renamed'),
    );
    harness.store.put(
      inner,
      _node(inner, wide, children: List.of(innerIds), name: 'inner renamed'),
    );
    harness.publish();
    expect(controller.visibleNodes[controller.indexOfNode(intoInner)].depth, 3);
    expect(controller.visibleNodes[controller.indexOfNode(intoRoot)].depth, 0);
    expect(controller.visibleNodes[controller.indexOfNode(intoWide)].depth, 2);
    expect(controller.indexOfNode(removed), -1);
    expect(controller.indexOfNode(removedInner), -1);
    expect(
      controller.visibleNodes[controller.indexOfNode(inner)].name,
      'inner renamed',
    );
    expect(
      controller.visibleNodes[controller.indexOfNode(stable.id)],
      same(stable),
    );
    expect(controller.selection.selectedIds, contains(leaf));
    final newInnerIndex = controller.indexOfNode(inner);
    final indexed = controller.visibleNodes as tree.IndexedVisibleRows;
    final slice = indexed.getRange(newInnerIndex - 1, newInnerIndex + 3);
    expect(
      slice.map(_fields).toList(),
      controller.visibleNodes
          .sublist(newInnerIndex - 1, newInnerIndex + 3)
          .map(_fields)
          .toList(),
    );
    expect(
      (initial as tree.IndexedVisibleRows).indexOfVisibleNode(
        leaf,
        initialData,
      ),
      originalLeafIndex,
    );
    expect(initial[originalHeaderIndex].name, inner);
    expect(initial[originalLeafIndex].depth, 4);

    harness.collapse(inner);
    expect(controller.indexOfNode(leaf), -1);
    final hidden = controller.visibleNodes;
    harness.store.put(leaf, _node(leaf, tiny, name: 'changed while hidden'));
    harness.publish();
    expect(controller.visibleNodes, same(hidden));
    harness.expand([inner, tiny]);
    expect(
      controller.visibleNodes[controller.indexOfNode(leaf)].name,
      'changed while hidden',
    );
    harness.collapse(wide);
    harness.expand([wide, inner, tiny]);
    harness.filter('changed while hidden');
    harness.filter('');
    harness.check();
  });

  test('wide nested mixed directory recovers from threshold and malformed order changes', () {
    final seed = _wideRootFixture(2050);
    final ids = List<String>.of(seed[_root]!.childIds);
    for (final id in ids) {
      seed[id] = _node(id, 'wide');
    }
    ids.insert(200, 'sub');
    seed['sub'] = _node('sub', 'wide', children: ['leaf']);
    seed['leaf'] = _node('leaf', 'sub');
    seed['wide'] = _node('wide', _root, children: List.of(ids));
    seed[_root] = _node(_root, '', children: ['wide']);
    final harness = _Harness(seed);
    addTearDown(harness.dispose);
    harness.expand(['wide', 'sub']);
    final initial = harness.controller.visibleNodes;
    final deleted = ids.sublist(ids.length - 4);
    ids.removeRange(ids.length - 4, ids.length);
    for (final id in deleted) {
      harness.store.remove(id);
    }
    harness.store.put('wide', _node('wide', _root, children: List.of(ids)));
    harness.publish();
    for (final id in deleted) {
      expect(harness.controller.indexOfNode(id), -1);
      harness.store.put(id, _node(id, 'wide'));
    }
    ids.addAll(deleted);
    harness.store.put('wide', _node('wide', _root, children: List.of(ids)));
    harness.publish();
    expect(initial.length, harness.controller.visibleNodes.length);
    final malformed = Map<String, tree.TreeNode>.of(harness.data.nodes);
    malformed['wide'] = _node('wide', _root, children: [...ids, ids.first]);
    final bad = _data(Map.unmodifiable(malformed));
    const expanded = {'wide', 'sub'};
    harness.strategy.prepareUpdate(bad, {'wide'});
    final rows = harness.strategy.flatten(data: bad, expandedIds: expanded);
    expect(rows, isNot(isA<tree.IndexedVisibleRows>()));
    _expectRows(
      rows,
      const _ReferenceFlatten().flatten(data: bad, expandedIds: expanded),
    );
    harness.strategy.prepareUpdate(harness.data, null);
    _expectRows(
      harness.strategy.flatten(data: harness.data, expandedIds: expanded),
      harness.reference.visibleNodes,
    );
  });

  for (final nested in [false, true]) {
    test(
      'compact wide file blocks preserve rows through promotion and demotion (nested=$nested)',
      () {
        final seed = _wideRootFixture(3000);
        final ids = List<String>.of(seed[_root]!.childIds);
        final parent = nested ? 'wide' : _root;
        const folder = 'existing-folder';
        const target = 'file-260.dart';
        const leaf = 'new-leaf';
        const stableId = 'file-261.dart';
        const distantId = 'file-2900.dart';
        for (final id in ids) {
          seed[id] = _node(id, parent);
        }
        ids.insert(nested ? 1800 : 0, folder);
        seed[folder] = _node(folder, parent, children: ['existing-leaf']);
        seed['existing-leaf'] = _node('existing-leaf', folder);
        if (nested) {
          seed[_root] = _node(_root, '', children: [parent]);
          seed[parent] = _node(parent, _root, children: List.of(ids));
        } else {
          seed[_root] = _node(_root, '', children: List.of(ids));
        }
        // A detached child of a file is not a visible row.
        seed['detached'] = _node('detached', target);
        final harness = _Harness(seed);
        addTearDown(harness.dispose);
        harness.expand([if (nested) parent, folder]);
        final controller = harness.controller;
        final initial = controller.visibleNodes as tree.IndexedVisibleRows;
        final initialData = harness.data;
        final targetIndex = controller.indexOfNode(target);
        final stable = initial[controller.indexOfNode(stableId)];
        final distant = initial[controller.indexOfNode(distantId)];
        final initialTarget = initial[targetIndex];
        expect(initialTarget.type, tree.NodeType.file);
        expect(controller.indexOfNode('detached'), -1);
        harness.select(stableId);
        harness.store.put(target, _node(target, parent, children: [leaf]));
        harness.store.put(leaf, _node(leaf, target));
        harness.publish();
        harness.expand([target]);
        expect(
          controller.indexOfNode(leaf),
          controller.indexOfNode(target) + 1,
        );
        expect(
          controller.visibleNodes[controller.indexOfNode(leaf)].depth,
          nested ? 2 : 1,
        );
        expect(
          controller.visibleNodes[controller.indexOfNode(stableId)],
          same(stable),
        );
        expect(
          controller.visibleNodes[controller.indexOfNode(distantId)],
          same(distant),
        );
        expect(initial.indexOfVisibleNode(target, initialData), targetIndex);
        expect(initial[targetIndex], same(initialTarget));
        expect(initial.indexOfVisibleNode('detached', initialData), -1);
        expect(controller.selection.selectedIds, contains(stableId));

        // Metadata and length-changing edits around the promoted block.
        final removed = ids.removeAt(150);
        ids.insert(10, 'added-a');
        ids.insert(2600, 'added-b');
        harness.store.remove(removed);
        harness.store.put('added-a', _node('added-a', parent));
        harness.store.put('added-b', _node('added-b', parent));
        harness.store.put(
          parent,
          _node(parent, nested ? _root : '', children: List.of(ids)),
        );
        harness.store.put(
          'file-2000.dart',
          _node('file-2000.dart', parent, name: 'renamed'),
        );
        harness.publish();
        expect(controller.indexOfNode(removed), -1);
        expect(
          controller
              .visibleNodes[controller.indexOfNode('file-2000.dart')]
              .name,
          'renamed',
        );
        expect(
          controller.visibleNodes[controller.indexOfNode(stableId)],
          same(stable),
        );
        expect(
          controller.visibleNodes[controller.indexOfNode(distantId)],
          same(distant),
        );

        // Demote a previously mixed block after its last folder becomes a file.
        harness.store.remove(leaf);
        harness.store.put(target, _node(target, parent, name: 'file again'));
        harness.publish();
        expect(controller.indexOfNode(leaf), -1);
        expect(controller.indexOfNode('detached'), -1);
        expect(
          controller.visibleNodes[controller.indexOfNode(target)].type,
          tree.NodeType.file,
        );
        expect(
          controller.visibleNodes[controller.indexOfNode(stableId)],
          same(stable),
        );
        expect(
          controller.visibleNodes[controller.indexOfNode(distantId)],
          same(distant),
        );
        final rows = controller.visibleNodes as tree.IndexedVisibleRows;
        final at = controller.indexOfNode(target);
        for (final start in [0, 127, 255, at - 2, rows.length - 4]) {
          final end = start + 4;
          expect(
            rows.getRange(start, end).map(_fields).toList(),
            rows.sublist(start, end).map(_fields).toList(),
          );
        }
        expect(() => rows[0] = initialTarget, throwsUnsupportedError);
        expect(() => rows.length = 0, throwsUnsupportedError);
        expect(initial[targetIndex], same(initialTarget));
        harness.filter('file again');
        harness.filter('');
        harness.check();
      },
    );
  }

  test(
    'compact wide file blocks avoid duplicate graph reads on cold build',
    () {
      final seed = _wideRootFixture(6000);
      final ids = List<String>.of(seed[_root]!.childIds);
      ids.insert(0, 'folder');
      seed['folder'] = _node('folder', _root, children: ['leaf']);
      seed['leaf'] = _node('leaf', 'folder');
      seed[_root] = _node(_root, '', children: ids);
      final expected = const _ReferenceFlatten().flatten(
        data: _data(seed),
        expandedIds: {'folder'},
      );

      int run(bool compact) {
        final graph = _CountedRootNodes(Map.unmodifiable(seed));
        final data = _data(graph);
        final strategy = WorkspaceExplorerFlattenStrategy(
          compactWideFileBlocks: compact,
        );
        final rows = strategy.flatten(data: data, expandedIds: {'folder'});
        final reads = graph.reads;
        _expectRows(rows, expected);
        final indexed = rows as tree.IndexedVisibleRows;
        for (var i = 0; i < rows.length; i++) {
          expect(indexed.indexOfVisibleNode(rows[i].id, data), i);
        }
        return reads;
      }

      final before = run(false);
      final after = run(true);
      expect(before, greaterThanOrEqualTo(12000));
      expect(after, lessThan(6100));
      expect(after, lessThan(before * 0.55));
      // ignore: avoid_print
      print('Compact wide root cold node lookups: $before -> $after');
    },
  );

  for (final compact in [false, true]) {
    test(
      'packed wide position index isolates rebuild lineages (compact=$compact)',
      () {
        final seed = _wideRootFixture(3300);
        final ids = List<String>.of(seed[_root]!.childIds);
        const folder = 'folder';
        const leaf = 'folder/leaf';
        ids.insert(127, folder);
        seed[folder] = _node(folder, _root, children: [leaf]);
        seed[leaf] = _node(leaf, folder);
        seed[_root] = _node(_root, '', children: List.of(ids));
        final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
          ..replace(seed.entries);
        final strategy = WorkspaceExplorerFlattenStrategy(
          compactWidePositionIndex: compact,
        );
        var data = _data(store.snapshot());
        strategy.prepareUpdate(data, store.takeChangedKeys());
        final controller = tree.DirectoryTreeController(
          data: data,
          flattenStrategy: strategy,
          immutableVisibleRows: true,
          lazyLookupIndexes: true,
        );
        addTearDown(controller.dispose);
        controller.expansions.expandAll([folder]);
        final firstData = data;
        final first = controller.visibleNodes as tree.IndexedVisibleRows;
        final oldFirst = first.first;
        final oldLast = first.last;
        final oldFolderIndex = controller.indexOfNode(folder);
        final removed = <String>[];

        void publish() {
          store.put(_root, _node(_root, '', children: List.of(ids)));
          data = _data(store.snapshot());
          strategy.prepareUpdate(data, store.takeChangedKeys());
          controller.rebuild(data);
          final rows = controller.visibleNodes;
          _expectRows(
            rows,
            const _ReferenceFlatten().flatten(
              data: data,
              expandedIds: {folder},
            ),
          );
          expect(rows, isA<tree.IndexedVisibleRows>());
          for (var i = 0; i < rows.length; i++) {
            expect(controller.indexOfNode(rows[i].id), i);
          }
          for (final id in removed) {
            expect(controller.indexOfNode(id), -1);
          }
          expect(
            controller.indexOfNode(leaf),
            controller.indexOfNode(folder) + 1,
          );
          expect(first.indexOfVisibleNode(folder, firstData), oldFolderIndex);
          expect(first.first, same(oldFirst));
          expect(first.last, same(oldLast));
          expect(first.indexOfVisibleNode(oldFirst.id, firstData), 0);
          expect(
            first.indexOfVisibleNode(oldLast.id, firstData),
            first.length - 1,
          );
        }

        // New stable keys must not match numeric keys from an earlier
        // compact base, even if the replacement has identical cardinality.
        final swap = ids.first;
        ids[0] = ids.last;
        ids[ids.length - 1] = swap;
        publish();
        expect(controller.visibleNodes.first, same(oldLast));
        expect(controller.visibleNodes.last, same(oldFirst));
        expect(
          controller.indexOfNode(swap),
          controller.visibleNodes.length - 1,
        );

        // Retire and create separated blocks many times. This crosses the
        // overlay budget and exercises slot reuse after compact rebuilds.
        for (var batch = 0; batch < 25; batch++) {
          for (var i = 0; i < 6; i++) {
            final at = 200 + i * 480 + (batch * 19) % 90;
            final id = ids.removeAt(at);
            expect(id, isNot(folder));
            store.remove(id);
            removed.add(id);
            final added = 'packed-$batch-$i';
            ids.insert(at - 80, added);
            store.put(added, _node(added, _root));
          }
          publish();
        }
        final restored = removed.removeAt(0);
        ids.insert(128, restored);
        store.put(restored, _node(restored, _root));
        publish();
        expect(controller.indexOfNode(restored), greaterThanOrEqualTo(128));

        // Duplicate order must be rejected even when the ID is already
        // mapped by a packed slot, then a clean graph must recover.
        final malformed = Map<String, tree.TreeNode>.of(data.nodes);
        malformed[_root] = _node(_root, '', children: [...ids, ids.first]);
        final bad = _data(Map.unmodifiable(malformed));
        strategy.prepareUpdate(bad, {_root});
        final fallback = strategy.flatten(data: bad, expandedIds: {folder});
        expect(fallback, isNot(isA<tree.IndexedVisibleRows>()));
        _expectRows(
          fallback,
          const _ReferenceFlatten().flatten(data: bad, expandedIds: {folder}),
        );
        strategy.prepareUpdate(data, null);
        final recovered = strategy.flatten(data: data, expandedIds: {folder});
        _expectRows(recovered, controller.visibleNodes);
        expect(recovered, isA<tree.IndexedVisibleRows>());
      },
    );
  }

  for (final mode in [
    'phase54',
    'nested',
    'root',
    'index-nested',
    'index-root',
  ]) {
    test(
      mode == 'phase54'
          ? 'benchmark wide nested mixed directory incremental publications'
          : mode.startsWith('index-')
          ? 'benchmark packed wide position index $mode'
          : 'benchmark compact wide file blocks $mode',
      () {
        final seed = _wideRootFixture(40000);
        final initialIds = List<String>.of(seed[_root]!.childIds);
        final parent = mode.endsWith('root') ? _root : 'large';
        for (final id in initialIds) {
          seed[id] = _node(id, parent);
        }
        final folders = <String>[];
        for (var i = 0; i < 16; i++) {
          final folder = 'nested-mixed-$i';
          final leaves = [for (var j = 0; j < 24; j++) '$folder/leaf-$j'];
          initialIds.insert(i * 2300, folder);
          folders.add(folder);
          seed[folder] = _node(folder, parent, children: leaves);
          for (final id in leaves) {
            seed[id] = _node(id, folder);
          }
        }
        if (parent == _root) {
          seed[_root] = _node(_root, '', children: List.of(initialIds));
        } else {
          seed[parent] = _node(
            parent,
            'wrapper',
            children: List.of(initialIds),
          );
          seed['wrapper'] = _node('wrapper', _root, children: [parent]);
          seed[_root] = _node(_root, '', children: ['wrapper']);
        }
        ({int elapsed, int cold, int lookup, int checksum, List<Object> rows})
        run(bool optimized, bool structural) {
          final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
            ..replace(seed.entries);
          final strategy = WorkspaceExplorerFlattenStrategy(
            wideMixedBranches: mode != 'phase54' || optimized,
            compactWideFileBlocks:
                mode.startsWith('index-') || (mode != 'phase54' && optimized),
            compactWidePositionIndex: mode.startsWith('index-') && optimized,
          );
          final initial = _data(store.snapshot());
          strategy.prepareUpdate(initial, store.takeChangedKeys());
          final coldWatch = Stopwatch()..start();
          final controller = tree.DirectoryTreeController(
            data: initial,
            flattenStrategy: strategy,
            immutableVisibleRows: true,
            lazyLookupIndexes: true,
          );
          controller.expansions.expandAll([
            if (parent != _root) ...['wrapper', parent],
            ...folders.take(8),
          ]);
          final stable = controller.visibleNodes.last;
          final initialIndex = controller.indexOfNode(stable.id);
          coldWatch.stop();
          expect(initialIndex, controller.visibleNodes.length - 1);
          var children = List<String>.of(initialIds);
          var elapsed = 0;
          for (var batch = 0; batch < 12; batch++) {
            final watch = Stopwatch()..start();
            String? removedA;
            String? removedB;
            String? addedA;
            String? addedB;
            if (structural) {
              children = List<String>.of(children);
              removedA = children.removeAt(10000 + batch * 3);
              removedB = children.removeAt(34000 + batch * 5);
              addedA = 'nested-a-$batch';
              addedB = 'nested-b-$batch';
              children.insert(100 + batch * 7, addedA);
              children.insert(22000 + batch * 11, addedB);
              store.remove(removedA);
              store.remove(removedB);
              store.put(addedA, _node(addedA, parent));
              store.put(addedB, _node(addedB, parent));
              store.put(parent, seed[parent]!.copyWith(childIds: children));
            } else {
              for (var i = 0; i < 24; i++) {
                final id = 'file-${38000 - batch * 30 - i}.dart';
                store.put(id, seed[id]!.copyWith(name: 'batch-$batch-$i'));
              }
            }
            final leaf = '${folders[batch % 8]}/leaf-0';
            store.put(leaf, seed[leaf]!.copyWith(name: 'leaf-$batch'));
            final data = _data(store.snapshot());
            strategy.prepareUpdate(data, store.takeChangedKeys());
            controller.rebuild(data);
            if (batch.isEven) {
              controller.expansions.expandAll([folders[8]]);
            } else {
              controller.collapse(folders[8]);
            }
            final leafIndex = controller.indexOfNode(leaf);
            final stableIndex = controller.indexOfNode(stable.id);
            final leafRow = controller.visibleNodes[leafIndex];
            if (structural) {
              expect(controller.indexOfNode(removedA!), -1);
              expect(controller.indexOfNode(removedB!), -1);
              expect(
                controller.visibleNodes[controller.indexOfNode(addedA!)].id,
                addedA,
              );
              expect(
                controller.visibleNodes[controller.indexOfNode(addedB!)].id,
                addedB,
              );
            }
            watch.stop();
            elapsed += watch.elapsedMicroseconds;
            expect(leafRow.name, 'leaf-$batch');
            expect(stableIndex, controller.visibleNodes.length - 1);
            if (optimized || mode != 'phase54') {
              expect(controller.visibleNodes.last, same(stable));
            }
          }
          var checksum = 0;
          var lookup = 0;
          if (mode.startsWith('index-')) {
            final watch = Stopwatch()..start();
            // Two complete passes in a deterministic non-sequential order.
            for (var round = 0; round < 2; round++) {
              for (var i = 0; i < initialIds.length; i++) {
                final id = initialIds[(i * 131 + round) % initialIds.length];
                checksum += controller.indexOfNode(id);
              }
            }
            watch.stop();
            lookup = watch.elapsedMicroseconds;
          }
          final rows = controller.visibleNodes.map(_fields).toList();
          controller.dispose();
          return (
            elapsed: elapsed,
            cold: coldWatch.elapsedMicroseconds,
            lookup: lookup,
            checksum: checksum,
            rows: rows,
          );
        }

        for (final structural in [false, true]) {
          final reference = run(false, structural);
          final before = <int>[];
          final after = <int>[];
          final beforeCold = <int>[];
          final afterCold = <int>[];
          final beforeLookup = <int>[];
          final afterLookup = <int>[];
          for (var sample = 0; sample < 7; sample++) {
            for (final optimized
                in sample.isEven ? [false, true] : [true, false]) {
              final result = run(optimized, structural);
              expect(result.rows, reference.rows);
              expect(result.checksum, reference.checksum);
              (optimized ? afterLookup : beforeLookup).add(result.lookup);
              (optimized ? after : before).add(result.elapsed);
              (optimized ? afterCold : beforeCold).add(result.cold);
            }
          }
          before.sort();
          after.sort();
          beforeCold.sort();
          afterCold.sort();
          beforeLookup.sort();
          afterLookup.sort();
          final oldMs = before[3] / 1000;
          final newMs = after[3] / 1000;
          // ignore: avoid_print
          print(
            'Explorer wide blocks mode=$mode structural=$structural nodes=${seed.length} old_ms=$oldMs new_ms=$newMs speedup=${oldMs / newMs} cold_old_ms=${beforeCold[3] / 1000} cold_new_ms=${afterCold[3] / 1000} lookup_old_ms=${beforeLookup[3] / 1000} lookup_new_ms=${afterLookup[3] / 1000}',
          );
        }
      },
      skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
      timeout: const Timeout(Duration(minutes: 10)),
    );
  }

  for (final wideRoot in [false, true]) {
    test('single path lookup reads each ancestor once (wide=$wideRoot)', () {
      final seed = _pathLookupFixture(4, 2500, wideRoot: wideRoot);
      final expanded = _pathExpanded(seed);
      const target = 'dir-3/file-2499.dart';
      final expected = const _ReferenceFlatten().flatten(
        data: _data(seed),
        expandedIds: expanded,
      );

      int run(bool singlePath) {
        final graph = _CountedRootNodes(Map.unmodifiable(seed));
        final data = _data(graph);
        final strategy = WorkspaceExplorerFlattenStrategy(
          singlePathLookup: singlePath,
        );
        final rows = strategy.flatten(data: data, expandedIds: expanded);
        _expectRows(rows, expected);
        final indexed = rows as tree.IndexedVisibleRows;
        graph.reads = 0;
        expect(
          indexed.indexOfVisibleNode(target, data),
          expected.indexWhere((row) => row.id == target),
        );
        final reads = graph.reads;
        for (var i = 0; i < rows.length; i++) {
          expect(indexed.indexOfVisibleNode(rows[i].id, data), i);
        }
        expect(indexed.indexOfVisibleNode(_root, data), -1);
        expect(indexed.indexOfVisibleNode('unknown-file', data), -1);
        // Collapse a branch while retaining its nodes; they must not be
        // resolved through the old route or a direct-file index.
        final hidden = strategy.flatten(
          data: data,
          expandedIds: {...expanded}..remove('dir-3'),
        );
        expect(
          (hidden as tree.IndexedVisibleRows).indexOfVisibleNode(target, data),
          -1,
        );
        expect(
          indexed.indexOfVisibleNode(target, data),
          expected.indexWhere((row) => row.id == target),
        );
        return reads;
      }

      final before = run(false);
      final after = run(true);
      expect(after, 6);
      expect(before, greaterThanOrEqualTo(20));
      // ignore: avoid_print
      print('Single path graph reads wide=$wideRoot: $before -> $after');
    });
  }

  test(
    'single path lookup handles deep flattened tails and malformed chains',
    () {
      final seed = _pathLookupFixture(2, 2500, wideRoot: true);
      final expanded = _pathExpanded(seed);
      // Add a deep expanded tail beyond the segmented recursion limit.
      final children = List<String>.of(seed['inner']!.childIds);
      children.add('deep-0');
      seed['inner'] = _node('inner', 'outer', children: children);
      for (var i = 0; i < 40; i++) {
        final id = 'deep-$i';
        seed[id] = _node(
          id,
          i == 0 ? 'inner' : 'deep-${i - 1}',
          children: [i == 39 ? 'deep-leaf' : 'deep-${i + 1}'],
        );
        expanded.add(id);
      }
      seed['deep-leaf'] = _node('deep-leaf', 'deep-39');
      final data = _data(Map.unmodifiable(seed));
      final strategy = WorkspaceExplorerFlattenStrategy();
      final rows = strategy.flatten(
        data: data,
        expandedIds: expanded,
      ) as tree.IndexedVisibleRows;
      final expected = const _ReferenceFlatten().flatten(
        data: data,
        expandedIds: expanded,
      );
      _expectRows(rows, expected);
      final at = rows.indexOfVisibleNode('deep-leaf', data);
      expect(at, greaterThan(0));
      expect(rows[at].id, 'deep-leaf');
      for (var i = 0; i < rows.length; i++) {
        expect(rows.indexOfVisibleNode(rows[i].id, data), i);
      }

      // Query immutable rows with separate graph snapshots containing
      // broken parent routes. No missing/cyclic/detached path may hang
      // or accidentally return a row from an unrelated segment.
      final broken = Map<String, tree.TreeNode>.of(seed);
      broken['deep-0'] = _node('deep-0', 'deep-20', children: ['deep-1']);
      expect(rows.indexOfVisibleNode('deep-leaf', _data(broken)), -1);
      broken['deep-0'] = _node('deep-0', 'absent-parent', children: ['deep-1']);
      expect(rows.indexOfVisibleNode('deep-leaf', _data(broken)), -1);
      broken['deep-0'] = _node('deep-0', 'root-file-0', children: ['deep-1']);
      expect(rows.indexOfVisibleNode('deep-leaf', _data(broken)), -1);
      broken['deep-0'] = _node('deep-0', 'deep-0', children: ['deep-1']);
      expect(rows.indexOfVisibleNode('deep-leaf', _data(broken)), -1);
      broken['deep-0'] = seed['deep-0']!;
      broken['deep-20'] = _node('wrong-id', 'deep-19', children: ['deep-21']);
      expect(rows.indexOfVisibleNode('deep-leaf', _data(broken)), -1);
      expect(rows.indexOfVisibleNode('deep-leaf', data), at);
    },
  );

  test(
    'benchmark single path lookup in nested visible rows',
    () {
      for (final wideRoot in [false, true]) {
        final seed = _pathLookupFixture(16, 2500, wideRoot: wideRoot);
        final data = _data(Map.unmodifiable(seed));
        final expanded = _pathExpanded(seed);
        final ids = [
          for (var folder = 0; folder < 16; folder++)
            for (var file = 0; file < 2500; file++)
              'dir-$folder/file-$file.dart',
        ];
        final expected = const _ReferenceFlatten().flatten(
          data: data,
          expandedIds: expanded,
        );
        final indexes = {
          for (var i = 0; i < expected.length; i++) expected[i].id: i,
        };
        int checksum = 0;
        for (final id in ids) {
          checksum += indexes[id]!;
        }
        final before = <int>[];
        final after = <int>[];
        int run(bool optimized) {
          final strategy = WorkspaceExplorerFlattenStrategy(
            singlePathLookup: optimized,
          );
          final rows = strategy.flatten(
            data: data,
            expandedIds: expanded,
          ) as tree.IndexedVisibleRows;
          _expectRows(rows, expected);
          // Prime any leaf-local lookup indexes before timing.
          for (var i = 0; i < rows.length; i++) {
            expect(rows.indexOfVisibleNode(rows[i].id, data), i);
          }
          var actual = 0;
          final watch = Stopwatch()..start();
          for (var round = 0; round < 2; round++) {
            for (var i = 0; i < ids.length; i++) {
              actual += rows.indexOfVisibleNode(
                ids[(i * 131 + round) % ids.length],
                data,
              );
            }
          }
          watch.stop();
          expect(actual, checksum * 2);
          return watch.elapsedMicroseconds;
        }

        run(false);
        run(true);
        for (var sample = 0; sample < 7; sample++) {
          for (final optimized
              in sample.isEven ? [false, true] : [true, false]) {
            (optimized ? after : before).add(run(optimized));
          }
        }
        before.sort();
        after.sort();
        // ignore: avoid_print
        print(
          'Single path lookup wide=$wideRoot nodes=${seed.length} queries=${ids.length * 2} before_ms=${before[3] / 1000} after_ms=${after[3] / 1000} speedup=${before[3] / after[3]}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
}
