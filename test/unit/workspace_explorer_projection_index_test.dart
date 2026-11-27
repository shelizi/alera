import 'package:alera/src/features/workbench/application/workspace_explorer_projection_index.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter_test/flutter_test.dart';

native.WorkspaceFileEntry entry(
  String path, {
  bool directory = false,
  int revision = 1,
}) => native.WorkspaceFileEntry(
  relativePath: path,
  name: path.split('/').last,
  kind: directory
      ? native.WorkspaceFileKind.directory
      : native.WorkspaceFileKind.file,
  size: BigInt.from(revision),
  modifiedMillis: revision,
  contentToken: 'revision-$revision',
  isIgnored: false,
  isHidden: false,
  isSymlink: false,
  isProtected: false,
  hasChildrenHint: directory,
);

native.WorkspaceExplorerDirectoryChildren children(
  String path,
  List<native.WorkspaceFileEntry> entries,
) => native.WorkspaceExplorerDirectoryChildren(
  relativePath: path,
  children: entries,
);

native.WorkspaceExplorerEntryBinding binding(String path, {String? id}) =>
    native.WorkspaceExplorerEntryBinding(
      nodeId: id ?? 'path:$path',
      relativePath: path,
    );

native.WorkspaceExplorerTreeProjection projection(
  List<native.WorkspaceExplorerDirectoryChildren> directories, {
  List<native.WorkspaceExplorerEntryBinding>? bindings,
}) => native.WorkspaceExplorerTreeProjection(
  directories: directories,
  nodes: const [],
  entryBindings:
      bindings ??
      [
        for (final dir in directories)
          for (final row in dir.children) binding(row.relativePath),
      ],
);

native.WorkspaceExplorerProjectionDelta delta({
  List<native.WorkspaceExplorerDirectoryChildren> changed = const [],
  List<String> removed = const [],
  List<native.WorkspaceExplorerEntryBinding> bindings = const [],
  List<String> removedBindings = const [],
}) => native.WorkspaceExplorerProjectionDelta(
  version: BigInt.one,
  changedDirectories: changed,
  removedDirectoryPaths: removed,
  changedNodes: const [],
  removedNodeIds: const [],
  changedBindings: bindings,
  removedBindingNodeIds: removedBindings,
);

/// Independent full-rebuild oracle, as used by the original structural path.
final class FullIndex {
  final directories = <String, List<native.WorkspaceFileEntry>>{};
  final bindings = <String, String>{};
  Map<String, native.WorkspaceFileEntry> byPath = {};
  Map<String, native.WorkspaceFileEntry> byId = {};

  FullIndex(native.WorkspaceExplorerTreeProjection value) {
    for (final dir in value.directories) {
      directories[dir.relativePath] = dir.children;
    }
    for (final link in value.entryBindings) {
      bindings[link.nodeId] = link.relativePath;
    }
    rebuild();
  }

  void apply(native.WorkspaceExplorerProjectionDelta value) {
    for (final path in value.removedDirectoryPaths) {
      directories.remove(path);
    }
    for (final dir in value.changedDirectories) {
      directories[dir.relativePath] = dir.children;
    }
    for (final id in value.removedBindingNodeIds) {
      bindings.remove(id);
    }
    for (final link in value.changedBindings) {
      bindings[link.nodeId] = link.relativePath;
    }
    rebuild();
  }

  void rebuild() {
    final sortedPaths = directories.keys.toList()..sort();
    final sortedIds = bindings.keys.toList()..sort();
    byPath = {
      for (final path in sortedPaths)
        for (final row in directories[path]!) row.relativePath: row,
    };
    byId = {for (final id in sortedIds) id: ?byPath[bindings[id]]};
  }
}

void expectParity(WorkspaceExplorerProjectionIndex actual, FullIndex expected) {
  expect(actual.childrenByDirectory, expected.directories);
  expect(actual.entryByPath, expected.byPath);
  expect(actual.entryByNodeId, expected.byId);
  expect(
    actual.snapshots().map((dir) => dir.relativePath),
    (expected.directories.keys.toList()..sort()),
  );
}

void main() {
  test(
    'structural and metadata deltas preserve untouched entry identities',
    () {
      final stable = entry('b/keep.txt');
      final initial = projection([
        children('', [
          entry('a', directory: true),
          entry('b', directory: true),
        ]),
        children('a', [entry('a/file.txt'), entry('a/sub', directory: true)]),
        children('a/sub', [entry('a/sub/deep.txt')]),
        children('b', [stable]),
      ]);
      final actual = WorkspaceExplorerProjectionIndex()..replace(initial);
      final expected = FullIndex(initial);
      final updates = [
        delta(
          changed: [
            children('a', [
              entry('a/renamed.txt'),
              entry('a/sub', directory: true),
            ]),
          ],
          bindings: [binding('a/renamed.txt')],
          removedBindings: ['path:a/file.txt'],
        ),
        delta(
          changed: [
            children('a', [
              entry('a/renamed.txt', revision: 2),
              entry('a/sub', directory: true),
            ]),
          ],
        ),
        delta(
          changed: [
            children('a', [entry('a/renamed.txt'), entry('a/sub')]),
          ],
          removed: ['a/sub'],
          removedBindings: ['path:a/sub/deep.txt'],
        ),
        delta(
          changed: [
            children('', [entry('b', directory: true)]),
          ],
          removed: ['a'],
          removedBindings: ['path:a', 'path:a/renamed.txt', 'path:a/sub'],
        ),
        delta(
          changed: [
            children('', [
              entry('b', directory: true),
              entry('empty', directory: true),
            ]),
            children('empty', []),
          ],
          bindings: [binding('empty')],
        ),
        delta(),
      ];
      expectParity(actual, expected);
      for (final update in updates) {
        actual.apply(update);
        expected.apply(update);
        expectParity(actual, expected);
        expect(identical(actual.entryByPath['b/keep.txt'], stable), isTrue);
      }
      expect(
        actual.entryByPath.keys,
        unorderedEquals(['b', 'b/keep.txt', 'empty']),
      );
    },
  );

  test(
    'bindings remain authoritative including unbound and binding-only rows',
    () {
      final initial = projection(
        [
          children('', [entry('file'), entry('unbound')]),
        ],
        bindings: [binding('file')],
      );
      final actual = WorkspaceExplorerProjectionIndex()..replace(initial);
      final expected = FullIndex(initial);
      for (final update in [
        delta(
          changed: [
            children('', [entry('file', revision: 2), entry('unbound')]),
          ],
        ),
        delta(bindings: [binding('unbound')]),
        delta(removedBindings: ['path:file']),
        delta(
          changed: [
            children('', [entry('file', revision: 3), entry('unbound')]),
          ],
        ),
        delta(bindings: [binding('file')]),
      ]) {
        actual.apply(update);
        expected.apply(update);
        expectParity(actual, expected);
      }
      expect(actual.entryByNodeId['path:file']!.size, BigInt.from(3));
    },
  );

  test(
    'ambiguous directories or arbitrary binding IDs use complete indexes',
    () {
      final initial = projection(
        [
          children('', [
            entry('a', directory: true),
            entry('a/file', revision: 1),
          ]),
          children('a', [entry('a/file', revision: 2)]),
        ],
        bindings: [
          binding('a'),
          binding('a/file', id: 'custom-id'),
        ],
      );
      final actual = WorkspaceExplorerProjectionIndex()..replace(initial);
      final expected = FullIndex(initial);
      for (final update in [
        delta(
          changed: [
            children('', [
              entry('a', directory: true),
              entry('a/file', revision: 3),
            ]),
          ],
        ),
        delta(removed: ['a']),
        delta(bindings: [binding('a/file', id: 'another-id')]),
        delta(
          changed: [
            children('', [
              entry('a', directory: true),
              entry('a/file', revision: 4),
            ]),
          ],
        ),
      ]) {
        actual.apply(update);
        expected.apply(update);
        expectParity(actual, expected);
      }
      expect(actual.entryByNodeId['custom-id']!.size, BigInt.from(4));
      expect(actual.entryByNodeId['another-id']!.size, BigInt.from(4));
    },
  );

  test(
    'a noncanonical delta safely leaves incremental mode and reset reseeds',
    () {
      final initial = projection([
        children('', [entry('a', directory: true)]),
        children('a', [entry('a/file', revision: 1)]),
      ]);
      final actual = WorkspaceExplorerProjectionIndex()..replace(initial);
      final expected = FullIndex(initial);
      for (final update in [
        delta(
          changed: [
            children('', [
              entry('a', directory: true),
              entry('a/file', revision: 2),
            ]),
          ],
        ),
        delta(removed: ['a']),
        delta(bindings: [binding('a/file', id: 'alias')]),
      ]) {
        actual.apply(update);
        expected.apply(update);
        expectParity(actual, expected);
      }
      actual.clear();
      expect(actual.entryByPath, isEmpty);
      expect(actual.entryByNodeId, isEmpty);
      expect(actual.snapshots(), isEmpty);
      final next = projection([
        children('', [entry('new.txt')]),
      ]);
      actual.replace(next);
      expectParity(actual, FullIndex(next));
      actual.apply(delta(removedBindings: ['path:new.txt']));
      expect(actual.entryByNodeId, isEmpty);
      expect(actual.entryByPath.keys, ['new.txt']);
    },
  );

  test('cold session delta with an explicitly empty root can seed entries', () {
    final actual = WorkspaceExplorerProjectionIndex();
    final expected = FullIndex(projection([]));
    final updates = [
      delta(changed: [children('', [])]),
      delta(
        changed: [
          children('', [entry('hello')]),
        ],
        bindings: [binding('hello')],
      ),
    ];
    for (final update in updates) {
      actual.apply(update);
      expected.apply(update);
      expectParity(actual, expected);
    }
  });

  test('same-order metadata retains equal entry objects and authoritative bindings', () {
    final initialRows = [for (var i = 0; i < 6000; i++) entry('a/file-$i')];
    final initial = projection(
      [
        children('', [
          entry('a', directory: true),
          entry('b', directory: true),
        ]),
        children('a', initialRows),
        children('b', [entry('b/stable')]),
      ],
      bindings: [
        binding('a'),
        binding('b'),
        binding('b/stable'),
        for (var i = 0; i < initialRows.length; i++)
          if (i != 3) binding(initialRows[i].relativePath),
      ],
    );
    final actual = WorkspaceExplorerProjectionIndex()..replace(initial);
    final expected = FullIndex(initial);
    final oldList = actual.childrenByDirectory['a']!;
    final stable = actual.entryByPath['a/file-5999']!;
    final nextRows = [
      for (var i = 0; i < initialRows.length; i++)
        entry('a/file-$i', revision: i == 2 || i == 3 ? 2 : 1),
    ];
    final change = delta(
      changed: [children('a', nextRows)],
      bindings: [binding('a/file-3')],
      removedBindings: ['path:a/file-2'],
    );
    actual.apply(change);
    expected.apply(change);
    expectParity(actual, expected);
    expect(actual.entryByPath['a/file-5999'], same(stable));
    expect(actual.childrenByDirectory['a']![5999], same(stable));
    expect(actual.entryByNodeId['path:a/file-5999'], same(stable));
    expect(actual.entryByPath['a/file-2'], same(nextRows[2]));
    expect(actual.entryByNodeId['path:a/file-2'], isNull);
    expect(actual.entryByNodeId['path:a/file-3'], same(nextRows[3]));
    expect(oldList[2], same(initialRows[2]));
    expect(oldList[2].size, BigInt.one);
    final reconciled = actual.childrenByDirectory['a']!;
    final noop = delta(
      changed: [
        children('a', [
          for (var i = 0; i < nextRows.length; i++)
            entry('a/file-$i', revision: i == 2 || i == 3 ? 2 : 1),
        ]),
      ],
      bindings: [binding('a/file-2')],
    );
    actual.apply(noop);
    expected.apply(noop);
    expectParity(actual, expected);
    expect(actual.childrenByDirectory['a'], same(reconciled));
    expect(actual.entryByNodeId['path:a/file-2'], same(nextRows[2]));
    expect(
      actual.snapshots().firstWhere((d) => d.relativePath == 'a').children,
      same(reconciled),
    );
  });

  test('same-order metadata compares every native entry field', () {
    final original = entry('file');
    native.WorkspaceFileEntry variant(int field) => native.WorkspaceFileEntry(
      relativePath: original.relativePath,
      name: field == 0 ? 'new name' : original.name,
      kind: field == 1 ? native.WorkspaceFileKind.directory : original.kind,
      size: field == 2 ? BigInt.from(99) : original.size,
      modifiedMillis: field == 3 ? 99 : original.modifiedMillis,
      contentToken: field == 4 ? 'changed-token' : original.contentToken,
      isIgnored: field == 5,
      isHidden: field == 6,
      isSymlink: field == 7,
      isProtected: field == 8,
      hasChildrenHint: field == 9,
      gitStatus: field == 10 ? native.WorkspaceFileGitStatus.modified : null,
    );
    final initial = projection([
      children('', [original]),
    ]);
    final actual = WorkspaceExplorerProjectionIndex()..replace(initial);
    final expected = FullIndex(initial);
    for (var field = 0; field <= 10; field++) {
      final next = variant(field);
      final update = delta(
        changed: [
          children('', [next]),
        ],
      );
      actual.apply(update);
      expected.apply(update);
      expectParity(actual, expected);
      expect(actual.entryByPath['file'], same(next), reason: 'field $field');
      expect(actual.entryByNodeId['path:file'], same(next));
      expect(actual.childrenByDirectory['']!.single, same(next));
      final reset = delta(
        changed: [
          children('', [original]),
        ],
      );
      actual.apply(reset);
      expected.apply(reset);
      expectParity(actual, expected);
    }
  });

  test('sparse preflight retains parity for mixed or malformed deltas', () {
    final initial = projection([
      children('', [entry('a', directory: true), entry('b', directory: true)]),
      children('a', [entry('a/file')]),
      children('b', [entry('b/file'), entry('b/other')]),
    ]);
    final actual = WorkspaceExplorerProjectionIndex()..replace(initial);
    final expected = FullIndex(initial);
    final updates = [
      delta(
        changed: [
          children('a', [entry('a/file', revision: 2)]),
          children('b', [entry('b/other'), entry('b/file')]),
        ],
      ),
      delta(
        changed: [
          children('a', [entry('a/file', revision: 3)]),
          children('b', [entry('b/other'), entry('b/new')]),
        ],
        removedBindings: ['path:b/file'],
        bindings: [binding('b/new')],
      ),
      delta(
        changed: [
          children('a', [entry('a/file', revision: 4)]),
          children('a', [entry('a/file', revision: 5)]),
        ],
      ),
      delta(
        changed: [
          children('a', [entry('a/file', revision: 6)]),
          children('b', [entry('a/file', revision: 7), entry('b/new')]),
        ],
        bindings: [binding('a/file', id: 'alias')],
      ),
      delta(removed: ['b']),
      delta(
        changed: [
          children('a', [entry('a/file', revision: 8)]),
        ],
      ),
    ];
    for (final update in updates) {
      actual.apply(update);
      expected.apply(update);
      expectParity(actual, expected);
    }
    expect(actual.entryByNodeId['alias']!.size, BigInt.from(8));
  });

  test(
    'benchmark sparse metadata projection index publications',
    () {
      const count = 40000;
      const batches = 12;
      final paths = [for (var i = 0; i < count; i++) 'large/file-$i'];
      final initial = projection([
        children('', [entry('large', directory: true)]),
        children('large', [for (final path in paths) entry(path)]),
      ]);
      // Simulate fresh FRB-decoded objects for every entry in every native
      // directory replacement. Preserve previous revisions except at the
      // 24 paths edited in each batch. Build the input outside the timer.
      final revisions = List<int>.filled(count, 1);
      final updates = <native.WorkspaceExplorerProjectionDelta>[];
      for (var batch = 0; batch < batches; batch++) {
        for (var i = 0; i < 24; i++) {
          revisions[(batch * 2719 + i * 977) % count] += 1;
        }
        updates.add(
          delta(
            changed: [
              children('large', [
                for (var i = 0; i < count; i++)
                  entry(paths[i], revision: revisions[i]),
              ]),
            ],
          ),
        );
      }
      final expected = FullIndex(initial);
      for (final update in updates) {
        expected.apply(update);
      }
      final before = <int>[];
      final after = <int>[];
      int run(bool optimized) {
        final actual = WorkspaceExplorerProjectionIndex(
          sparseMetadata: optimized,
        )..replace(initial);
        final watch = Stopwatch()..start();
        for (final update in updates) {
          actual.apply(update);
        }
        watch.stop();
        expectParity(actual, expected);
        for (final path in paths) {
          expect(
            actual.entryByPath[path],
            same(actual.entryByNodeId['path:$path']),
          );
        }
        return watch.elapsedMicroseconds;
      }

      run(false);
      run(true);
      for (var sample = 0; sample < 7; sample++) {
        for (final optimized in sample.isEven ? [false, true] : [true, false]) {
          (optimized ? after : before).add(run(optimized));
        }
      }
      before.sort();
      after.sort();
      // ignore: avoid_print
      print(
        'Sparse metadata projection entries=$count batches=$batches before_ms=${before[3] / 1000} after_ms=${after[3] / 1000} speedup=${before[3] / after[3]}',
      );
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  test(
    'sparse structural delta retains unaffected entries across directory moves',
    () {
      final a = [for (var i = 0; i < 6000; i++) 'a/file-$i'];
      final b = [for (var i = 0; i < 2000; i++) 'b/file-$i'];
      final initial = projection([
        children('', [
          entry('a', directory: true),
          entry('b', directory: true),
          entry('retired', directory: true),
        ]),
        children('a', [for (final path in a) entry(path)]),
        children('b', [for (final path in b) entry(path)]),
        children('retired', [entry('retired/child')]),
      ]);
      final actual = WorkspaceExplorerProjectionIndex()..replace(initial);
      final baseline = WorkspaceExplorerProjectionIndex(sparseStructure: false)
        ..replace(initial);
      final expected = FullIndex(initial);
      final oldA = actual.childrenByDirectory['a']!;
      final oldB = actual.childrenByDirectory['b']!;
      final stableA = oldA.last;
      final stableB = oldB.last;
      final removed = a.removeAt(127);
      final moved = a.removeAt(3000);
      final back = b.removeAt(1000);
      a.insert(10, 'a/renamed');
      b.insert(700, 'b/moved');
      a.insert(5000, 'a/from-b');
      a.insert(3100, 'a/unbound');
      final nextA = [
        for (final path in a)
          entry(path, revision: path == 'a/file-512' ? 2 : 1),
      ];
      final nextB = [for (final path in b) entry(path)];
      final update = delta(
        changed: [
          children('b', nextB),
          children('', [
            entry('a', directory: true),
            entry('b', directory: true),
            entry('fresh', directory: true),
          ]),
          children('fresh', [entry('fresh/child')]),
          children('a', nextA),
        ],
        removed: ['retired'],
        bindings: [
          binding('a/renamed'),
          binding('b/moved'),
          binding('a/from-b'),
          binding('fresh'),
          binding('fresh/child'),
        ],
        removedBindings: [
          'path:$removed',
          'path:$moved',
          'path:$back',
          'path:retired',
        ],
      );

      void publish(native.WorkspaceExplorerProjectionDelta value) {
        actual.apply(value);
        baseline.apply(value);
        expected.apply(value);
        expectParity(actual, expected);
        expectParity(baseline, expected);
        for (final entry in actual.entryByNodeId.entries) {
          expect(
            entry.value,
            same(actual.entryByPath[entry.value.relativePath]),
          );
        }
      }

      publish(update);
      expect(actual.entryByPath[stableA.relativePath], same(stableA));
      expect(
        actual.entryByNodeId['path:${stableA.relativePath}'],
        same(stableA),
      );
      expect(actual.childrenByDirectory['a']!.last, same(stableA));
      expect(actual.childrenByDirectory['b']!.last, same(stableB));
      expect(baseline.entryByPath[stableA.relativePath], isNot(same(stableA)));
      expect(actual.entryByPath['a/file-512']!.size, BigInt.two);
      expect(actual.entryByNodeId['path:a/unbound'], isNull);
      expect(actual.entryByPath[removed], isNull);
      expect(actual.entryByPath[moved], isNull);
      expect(actual.entryByPath[back], isNull);
      expect(actual.entryByNodeId['path:retired/child'], isNull);
      expect(oldA.length, 6000);
      expect(oldB.length, 2000);
      expect(oldA[512].size, BigInt.one);

      // Reinsert an old path after deletion, and restore a dangling
      // authoritative binding when its directory returns.
      a.insert(128, removed);
      publish(
        delta(
          changed: [
            children('a', [
              for (final path in a)
                entry(
                  path,
                  revision: path == removed || path == 'a/file-512' ? 2 : 1,
                ),
            ]),
            children('', [
              entry('a', directory: true),
              entry('b', directory: true),
              entry('fresh', directory: true),
              entry('retired', directory: true),
            ]),
            children('retired', [entry('retired/child', revision: 3)]),
          ],
          bindings: [
            binding(removed),
            binding('a/unbound'),
            binding('retired'),
          ],
        ),
      );
      expect(actual.entryByPath[stableA.relativePath], same(stableA));
      expect(actual.entryByNodeId['path:$removed']!.size, BigInt.two);
      expect(actual.entryByNodeId['path:a/unbound'], isNotNull);
      expect(actual.entryByNodeId['path:retired/child']!.size, BigInt.from(3));
    },
  );

  test('sparse structural bounds preserve parity at and beyond 64 edits', () {
    final paths = [for (var i = 0; i < 2000; i++) 'file-$i'];
    final initial = projection([
      children('', [for (final path in paths) entry(path)]),
    ]);
    for (final count in [32, 33]) {
      final actual = WorkspaceExplorerProjectionIndex()..replace(initial);
      final expected = FullIndex(initial);
      final stable = actual.entryByPath[paths.last]!;
      final next = List<String>.of(paths);
      final removed = <String>[];
      final added = <String>[];
      for (var i = 0; i < count; i++) {
        removed.add(next.removeAt(100 + i * 7));
        final id = 'new-$i';
        added.add(id);
        next.insert(20 + i * 3, id);
      }
      final update = delta(
        changed: [
          children('', [for (final path in next) entry(path)]),
        ],
        bindings: [for (final path in added) binding(path)],
        removedBindings: [for (final path in removed) 'path:$path'],
      );
      actual.apply(update);
      expected.apply(update);
      expectParity(actual, expected);
      expect(
        identical(actual.entryByPath[paths.last], stable),
        count == 32,
        reason: 'structural budget includes both insertions and deletions',
      );
    }
  });

  test('sparse structural preflight rejects duplicates, bad ownership and reorders', () {
    final initial = projection([
      children('', [entry('a', directory: true), entry('b', directory: true)]),
      children('a', [entry('a/first'), entry('a/middle'), entry('a/last')]),
      children('b', [entry('b/file')]),
    ]);
    final invalidLists = [
      ['a/first', 'a/new', 'a/new', 'a/middle', 'a/last'],
      ['a/first', 'a/middle', 'a/first', 'a/last'],
      ['a/middle', 'a/first', 'a/last'],
      ['a/first', 'a/middle', 'b/file', 'a/last'],
      ['a/first', 'a/middle', 'a/deeper/file', 'a/last'],
      ['a/first', 'a/middle', 'a/.', 'a/last'],
      ['a/first', 'a/middle', 'a/..', 'a/last'],
    ];
    for (final paths in invalidLists) {
      final actual = WorkspaceExplorerProjectionIndex()..replace(initial);
      final expected = FullIndex(initial);
      final stable = actual.entryByPath['a/last']!;
      final update = delta(
        changed: [
          children('b', [entry('b/file', revision: 2)]),
          children('a', [for (final path in paths) entry(path)]),
        ],
      );
      actual.apply(update);
      expected.apply(update);
      expectParity(actual, expected);
      expect(
        actual.entryByPath['a/last'],
        isNot(same(stable)),
        reason: paths.toString(),
      );
      expect(actual.entryByPath['b/file'], expected.byPath['b/file']);
    }
  });

  test(
    'sparse structural directory removal and replacement preserves precedence',
    () {
      final initial = projection([
        children('', [
          entry('a', directory: true),
          entry('b', directory: true),
        ]),
        children('a', [entry('a/first'), entry('a/last')]),
        children('b', [entry('b/file')]),
      ]);
      final actual = WorkspaceExplorerProjectionIndex()..replace(initial);
      final expected = FullIndex(initial);
      final updates = [
        delta(
          removed: ['a'],
          changed: [
            children('a', [entry('a/last'), entry('a/replaced')]),
          ],
          bindings: [binding('a/replaced')],
        ),
        delta(removed: ['a', 'a', 'absent']),
        delta(changed: [children('a', [])]),
        delta(
          changed: [
            children('a', [entry('a/last', revision: 2)]),
          ],
        ),
        delta(
          changed: [
            children('a', [entry('a/last', revision: 3)]),
            children('a', [entry('a/last', revision: 4)]),
          ],
        ),
      ];
      for (final update in updates) {
        actual.apply(update);
        expected.apply(update);
        expectParity(actual, expected);
      }
      expect(actual.entryByNodeId['path:a/last']!.size, BigInt.from(4));
    },
  );

  test(
    'benchmark sparse structural and mixed projection index publications',
    () {
      const count = 40000;
      const batches = 12;
      final a = [for (var i = 0; i < 20000; i++) 'a/file-$i'];
      final b = [for (var i = 0; i < 15000; i++) 'b/file-$i'];
      final c = [for (var i = 0; i < 5000; i++) 'c/file-$i'];
      final initial = projection([
        children('', [
          entry('a', directory: true),
          entry('b', directory: true),
          entry('c', directory: true),
        ]),
        children('a', [for (final path in a) entry(path)]),
        children('b', [for (final path in b) entry(path)]),
        children('c', [for (final path in c) entry(path)]),
      ]);
      final revisions = <String, int>{};
      final updates = <native.WorkspaceExplorerProjectionDelta>[];
      for (var batch = 0; batch < batches; batch++) {
        final removed = [
          a.removeAt(8000 + batch * 13),
          a.removeAt(17000 - batch * 17),
          b.removeAt(10000 + batch * 11),
        ];
        final added = ['a/renamed-$batch', 'b/moved-$batch', 'a/from-b-$batch'];
        a.insert(150 + batch * 7, added[0]);
        b.insert(6000 + batch * 13, added[1]);
        a.insert(13000 + batch * 19, added[2]);
        if (batch.isEven) {
          final path = 'a/extra-$batch';
          a.insert(1000 + batch * 3, path);
          added.add(path);
        } else {
          removed.add(b.removeAt(2000 + batch * 7));
        }
        for (final paths in [a, b, c]) {
          for (var i = 0; i < 8; i++) {
            final path = paths[(batch * 2719 + i * 977) % paths.length];
            revisions[path] = (revisions[path] ?? 1) + 1;
          }
        }
        updates.add(
          delta(
            changed: [
              children('a', [
                for (final path in a)
                  entry(path, revision: revisions[path] ?? 1),
              ]),
              children('b', [
                for (final path in b)
                  entry(path, revision: revisions[path] ?? 1),
              ]),
              children('c', [
                for (final path in c)
                  entry(path, revision: revisions[path] ?? 1),
              ]),
            ],
            removedBindings: [for (final path in removed) 'path:$path'],
            bindings: [for (final path in added) binding(path)],
          ),
        );
      }
      final expected = FullIndex(initial);
      for (final update in updates) {
        expected.apply(update);
      }
      final before = <int>[];
      final after = <int>[];
      int run(bool optimized) {
        final actual = WorkspaceExplorerProjectionIndex(
          sparseStructure: optimized,
        )..replace(initial);
        final watch = Stopwatch()..start();
        for (final update in updates) {
          actual.apply(update);
        }
        watch.stop();
        expectParity(actual, expected);
        expect(actual.entryByPath.length, count + 3);
        for (final path in [...a, ...b, ...c]) {
          expect(
            actual.entryByPath[path],
            same(actual.entryByNodeId['path:$path']),
          );
        }
        return watch.elapsedMicroseconds;
      }

      run(false);
      run(true);
      for (var sample = 0; sample < 7; sample++) {
        for (final optimized in sample.isEven ? [false, true] : [true, false]) {
          (optimized ? after : before).add(run(optimized));
        }
      }
      before.sort();
      after.sort();
      // ignore: avoid_print
      print(
        'Sparse mixed structural projection entries=$count batches=$batches before_ms=${before[3] / 1000} after_ms=${after[3] / 1000} speedup=${before[3] / after[3]}',
      );
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
}
