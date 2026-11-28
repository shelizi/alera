import 'package:alera/src/features/workbench/application/workspace_explorer_projection_index.dart';
import 'package:alera/src/features/workbench/application/workspace_explorer_flatten_strategy.dart';
import 'package:alera/src/features/workbench/application/workspace_explorer_node_snapshots.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/presentation/workspace_explorer.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:alera/src/shared/infra/git/git_explorer_status.dart';
import 'package:flutter_directory_tree/flutter_directory_tree.dart' as tree;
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
    'compact multi-directory replacement preserves order and external bindings',
    () {
      final a = [for (var i = 0; i < 2400; i++) entry('a/file-$i')];
      final b = [for (var i = 0; i < 1800; i++) entry('b/file-$i')];
      final z = [entry('z/stable'), entry('z/unbound')];
      final initial = projection(
        [
          children('z', z),
          children('b', b),
          children('', [
            entry('a', directory: true),
            entry('b', directory: true),
            entry('z', directory: true),
          ]),
          children('a', a),
        ],
        bindings: [
          binding('a'),
          binding('b'),
          binding('z'),
          for (final row in [...a, ...b])
            if (!row.relativePath.endsWith('-3')) binding(row.relativePath),
          binding('z/stable'),
          binding('a/latent'),
          binding('new/latent'),
        ],
      );
      final aNext = [
        for (var i = 1200; i < 3600; i++) entry('a/file-$i', revision: 2),
        entry('a/latent'),
      ];
      final bNext = [
        for (var i = 900; i < 2700; i++) entry('b/file-$i', revision: 2),
      ];
      final newRows = [
        for (var i = 0; i < 150; i++) entry('new/file-$i'),
        entry('new/latent'),
      ];
      final cases = [
        delta(
          changed: [children('b', bNext), children('a', aNext)],
          bindings: [
            binding('z/unbound'),
            binding('b/file-2000'),
            binding('a/file-2403'),
            binding('a/missing'),
            binding('z/unbound'),
            binding('b/file-2000'),
          ],
          removedBindings: [
            'path:z/stable',
            'path:b/file-901',
            'path:a/file-0',
            'path:b/file-901',
            'unknown',
          ],
        ),
        delta(
          removed: ['b', 'unknown', 'b'],
          changed: [
            children('', [
              entry('a', directory: true),
              entry('new', directory: true),
              entry('z', directory: true),
            ]),
            children('a', aNext),
            children('new', newRows),
          ],
          bindings: [
            binding('new'),
            binding('new/file-5'),
            binding('z/unbound'),
          ],
          removedBindings: ['path:b', 'path:b/file-1'],
        ),
        delta(
          removed: ['a', 'b', 'z', ''],
          changed: [
            children('b', bNext),
            children('a', aNext),
            children('new', newRows),
          ],
          bindings: [
            binding('z/unbound'),
            binding('b/file-2000'),
            binding('a/file-2403'),
          ],
          removedBindings: ['path:a/file-0'],
        ),
        delta(
          changed: [
            children('new', newRows),
            children('extra', [
              for (var i = 0; i < 150; i++) entry('extra/file-$i'),
            ]),
          ],
          bindings: [binding('new/file-3'), binding('z/unbound')],
        ),
        delta(
          changed: [
            children('a', a.reversed.toList()),
            children('b', b.reversed.toList()),
          ],
        ),
        delta(
          changed: [
            children('a', [...aNext, aNext.first]),
            children('b', bNext),
          ],
        ),
        delta(
          changed: [
            children('a', [...aNext, bNext.first]),
            children('b', bNext),
          ],
        ),
        delta(
          changed: [
            children('a', [...aNext, entry('a/..')]),
            children('b', bNext),
          ],
        ),
        delta(
          changed: [children('a', aNext), children('b', bNext)],
          bindings: [
            binding('z/unbound'),
            binding('a/file-2403', id: 'alias'),
            binding('b/file-2003', id: 'alias'),
          ],
        ),
        delta(
          changed: [
            children('a', [...aNext, entry('a/..')]),
            children('a', aNext),
            children('b', bNext),
          ],
        ),
        delta(
          changed: [
            children('a/..', [entry('a/../file')]),
            children('b', bNext),
          ],
        ),
      ];
      for (final first in cases) {
        final old = WorkspaceExplorerProjectionIndex(
          compactBatchReplacement: false,
        )..replace(initial);
        final next = WorkspaceExplorerProjectionIndex()..replace(initial);
        final oracle = FullIndex(initial);
        final watch = next.loadedDirectoryPaths;
        for (final update in [
          first,
          delta(
            bindings: [
              binding('a/file-1201'),
              binding('b/file-901'),
              binding('z/stable'),
            ],
          ),
          delta(
            changed: [
              children('a', [...a, entry('a/latent'), entry('a/missing')]),
              children('b', b),
            ],
          ),
          delta(removed: ['a', 'b', 'new']),
          delta(changed: [children('a', aNext), children('b', bNext)]),
        ]) {
          old.apply(update);
          next.apply(update);
          oracle.apply(update);
          expectParity(next, oracle);
          expect(next.entryByPath.keys.toList(), old.entryByPath.keys.toList());
          expect(
            next.entryByNodeId.keys.toList(),
            old.entryByNodeId.keys.toList(),
          );
          expect(
            next.childrenByDirectory.keys.toList(),
            old.childrenByDirectory.keys.toList(),
          );
          expect(next.loadedDirectoryPaths, old.loadedDirectoryPaths);
          expect(
            next.boundNodeIdsForPaths({
              'a/file-2403',
              'b/file-2003',
              'z/unbound',
            }).toList(),
            old.boundNodeIdsForPaths({
              'a/file-2403',
              'b/file-2003',
              'z/unbound',
            }).toList(),
          );
          for (final path in next.entryByPath.keys) {
            expect(next.entryByPath[path], same(old.entryByPath[path]));
          }
          if (!first.removedDirectoryPaths.contains('z')) {
            expect(next.childrenByDirectory['z'], same(z));
          }
        }
        expect(watch, {'', 'a', 'b', 'z'});
      }
    },
  );

  test(
    'benchmark compact Explorer multi-directory replacement',
    () {
      for (final (folders, files, changeCount, removeCount, addCount) in [
        (8, 5000, 8, 0, 0),
        (8, 5000, 4, 0, 0),
        (200, 200, 200, 0, 0),
        (200, 200, 0, 180, 0),
        (8, 5000, 0, 0, 8),
      ]) {
        final paths = [for (var i = 0; i < folders; i++) 'dir-$i'];
        final added = [for (var i = 0; i < addCount; i++) 'new-$i'];
        final dirs = [
          children('', [
            for (final p in [...paths, ...added]) entry(p, directory: true),
          ]),
          for (final p in paths)
            children(p, [for (var i = 0; i < files; i++) entry('$p/file-$i')]),
        ];
        final initial = projection(dirs);
        final removed = paths.take(removeCount).toSet();
        final replaced = paths.skip(removeCount).take(changeCount).toSet();
        final replacements = [
          if (removeCount > 0)
            children('', [
              for (final p in paths.skip(removeCount))
                entry(p, directory: true),
            ]),
          for (final p in replaced)
            children(p, [
              for (var i = files ~/ 2; i < files + files ~/ 2; i++)
                entry('$p/file-$i', revision: 2),
            ]),
          for (final p in added)
            children(p, [for (var i = 0; i < files; i++) entry('$p/file-$i')]),
        ];
        final update = delta(
          removed: removed.toList(),
          changed: replacements,
          bindings: [
            for (final p in replaced)
              for (var i = files; i < files + files ~/ 2; i++)
                binding('$p/file-$i'),
            for (final p in added)
              for (var i = 0; i < files; i++) binding('$p/file-$i'),
          ],
          removedBindings: [
            for (final p in removed) ...[
              'path:$p',
              for (var i = 0; i < files; i++) 'path:$p/file-$i',
            ],
            for (final p in replaced)
              for (var i = 0; i < files ~/ 2; i++) 'path:$p/file-$i',
          ],
        );
        final oracle = FullIndex(initial)..apply(update);
        final baseline =
            WorkspaceExplorerProjectionIndex(compactBatchReplacement: false)
              ..replace(initial)
              ..apply(update);
        final expectedPaths = baseline.entryByPath.keys.toList();
        final expectedIds = baseline.entryByNodeId.keys.toList();
        int run(bool compact) {
          final index = WorkspaceExplorerProjectionIndex(
            compactBatchReplacement: compact,
          )..replace(initial);
          final watch = Stopwatch()..start();
          index.apply(update);
          watch.stop();
          expect(index.entryByPath.keys.toList(), expectedPaths);
          expect(index.entryByNodeId.keys.toList(), expectedIds);
          expect(
            expectedPaths.every(
              (p) => identical(index.entryByPath[p], oracle.byPath[p]),
            ),
            isTrue,
          );
          expect(
            expectedIds.every(
              (id) => identical(index.entryByNodeId[id], oracle.byId[id]),
            ),
            isTrue,
          );
          return watch.elapsedMicroseconds;
        }

        run(false);
        run(true);
        final before = <int>[];
        final after = <int>[];
        for (var i = 0; i < 9; i++) {
          for (final compact in i.isEven ? [false, true] : [true, false]) {
            (compact ? after : before).add(run(compact));
          }
        }
        before.sort();
        after.sort();
        // ignore: avoid_print
        print(
          'Batch replacement folders=$folders changed=$changeCount removed=$removeCount added=$addCount '
          'before=${before[4] / 1000} after=${after[4] / 1000} '
          'speedup=${before[4] / after[4]}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'compact large directory replacement preserves fallback and binding order',
    () {
      final oldRows = [for (var i = 0; i < 200; i++) entry('a/file-$i')];
      final newRows = [
        for (var i = 100; i < 300; i++) entry('a/file-$i', revision: 2),
        entry('a/latent'),
      ];
      final stable = [entry('z/file-0'), entry('z/file-1')];
      final initial = projection(
        [
          children('', [
            entry('a', directory: true),
            entry('z', directory: true),
          ]),
          children('z', stable),
          children('a', oldRows),
        ],
        bindings: [
          binding('a'),
          binding('z'),
          binding('z/file-0'),
          for (final row in oldRows)
            if (!row.relativePath.endsWith('-3')) binding(row.relativePath),
          binding('a/latent'),
        ],
      );
      final cases = [
        delta(
          changed: [children('a', newRows)],
          bindings: [
            binding('a/file-200'),
            binding('a/file-200'),
            binding('a/file-103'),
            binding('a/missing'),
            binding('z/file-1'),
            binding('z/missing'),
            binding('a'),
          ],
          removedBindings: [
            'path:a/file-0',
            'path:a/file-101',
            'path:z/file-0',
          ],
        ),
        delta(changed: [children('a', oldRows.reversed.toList())]),
        delta(changed: [children('a', [])]),
        delta(
          changed: [
            children('a', [...newRows, newRows.first]),
          ],
        ),
        delta(
          changed: [
            children('a', [...newRows, stable.first]),
          ],
        ),
        delta(
          changed: [
            children('a', [...newRows, entry('a/..')]),
          ],
        ),
        delta(
          changed: [children('a', newRows)],
          bindings: [
            binding('z/file-1'),
            binding('a/file-200', id: 'alias'),
            binding('a/file-201', id: 'alias'),
            binding('a/file-102'),
          ],
        ),
      ];
      for (final first in cases) {
        final old = WorkspaceExplorerProjectionIndex(
          compactDirectoryReplacement: false,
        )..replace(initial);
        final next = WorkspaceExplorerProjectionIndex()..replace(initial);
        final oracle = FullIndex(initial);
        final watch = next.loadedDirectoryPaths;
        for (final update in [
          first,
          delta(
            bindings: [
              binding('a/file-101'),
              binding('a/missing'),
              binding('z/file-0'),
            ],
          ),
          delta(
            changed: [
              children('a', [
                ...oldRows,
                entry('a/missing'),
                entry('a/latent'),
              ]),
            ],
          ),
          delta(removed: ['a']),
          delta(changed: [children('a', newRows)]),
        ]) {
          old.apply(update);
          next.apply(update);
          oracle.apply(update);
          expectParity(next, oracle);
          expect(next.entryByPath.keys.toList(), old.entryByPath.keys.toList());
          expect(
            next.entryByNodeId.keys.toList(),
            old.entryByNodeId.keys.toList(),
          );
          expect(
            next.childrenByDirectory.keys.toList(),
            old.childrenByDirectory.keys.toList(),
          );
          expect(
            next.boundNodeIdsForPaths({
              'a/file-101',
              'a/file-201',
              'z/file-1',
            }).toList(),
            old.boundNodeIdsForPaths({
              'a/file-101',
              'a/file-201',
              'z/file-1',
            }).toList(),
          );
          for (final path in next.entryByPath.keys) {
            expect(next.entryByPath[path], same(old.entryByPath[path]));
          }
          expect(next.childrenByDirectory['z'], same(stable));
          if (identical(update, first)) {
            expect(next.loadedDirectoryPaths, same(watch));
          }
        }
        expect(watch, {'', 'a', 'z'});
      }
    },
  );

  test('compact replacement of all indexed rows retains latent bindings', () {
    final rows = [for (var i = 0; i < 200; i++) entry('file-$i')];
    final initial = projection(
      [children('', rows)],
      bindings: [
        for (final row in rows) binding(row.relativePath),
        binding('latent'),
      ],
    );
    final old = WorkspaceExplorerProjectionIndex(
      compactDirectoryReplacement: false,
    )..replace(initial);
    final next = WorkspaceExplorerProjectionIndex()..replace(initial);
    final oracle = FullIndex(initial);
    final watch = next.loadedDirectoryPaths;
    for (final update in [
      delta(
        changed: [
          children('', [
            for (var i = 100; i < 300; i++) entry('file-$i', revision: 2),
            entry('latent'),
          ]),
        ],
        bindings: [
          binding('file-250'),
          binding('missing'),
          binding('outside/file'),
        ],
        removedBindings: ['path:file-150', 'path:file-0'],
      ),
      delta(changed: [children('', [])]),
      delta(
        changed: [
          children('', [...rows, entry('missing'), entry('latent')]),
        ],
      ),
    ]) {
      old.apply(update);
      next.apply(update);
      oracle.apply(update);
      expectParity(next, oracle);
      expect(next.entryByPath.keys.toList(), old.entryByPath.keys.toList());
      expect(next.entryByNodeId.keys.toList(), old.entryByNodeId.keys.toList());
      expect(next.loadedDirectoryPaths, same(watch));
    }
  });

  test(
    'benchmark compact Explorer large loaded directory replacement',
    () {
      for (final (siblingCount, replacement, updateBindings) in [
        (0, 'half', true),
        (1000, 'half', true),
        (40000, 'half', true),
        (0, 'reorder', false),
      ]) {
        final prefix = siblingCount == 0 ? '' : 'a/';
        final path = siblingCount == 0 ? '' : 'a';
        final oldRows = [
          for (var i = 0; i < 40000; i++) entry('${prefix}file-$i'),
        ];
        final dirs = [
          if (siblingCount > 0)
            children('', [
              entry('a', directory: true),
              entry('z', directory: true),
            ]),
          children(path, oldRows),
          if (siblingCount > 0)
            children('z', [
              for (var i = 0; i < siblingCount; i++) entry('z/file-$i'),
            ]),
        ];
        final initial = projection(dirs);
        final newRows = replacement == 'reorder'
            ? oldRows.reversed.toList()
            : [
                for (var i = 20000; i < 60000; i++)
                  entry('${prefix}file-$i', revision: 2),
              ];
        final update = delta(
          changed: [children(path, newRows)],
          bindings: [
            if (updateBindings)
              for (var i = 20000; i < 40000; i++)
                binding(newRows[i].relativePath),
          ],
          removedBindings: [
            if (updateBindings)
              for (var i = 0; i < 20000; i++) 'path:${oldRows[i].relativePath}',
          ],
        );
        final oracle = FullIndex(initial)..apply(update);
        final baseline =
            WorkspaceExplorerProjectionIndex(compactDirectoryReplacement: false)
              ..replace(initial)
              ..apply(update);
        final expectedPaths = baseline.entryByPath.keys.toList();
        final expectedIds = baseline.entryByNodeId.keys.toList();
        int run(bool compact) {
          final index = WorkspaceExplorerProjectionIndex(
            compactDirectoryReplacement: compact,
          )..replace(initial);
          final watch = Stopwatch()..start();
          index.apply(update);
          watch.stop();
          expect(index.entryByPath.keys.toList(), expectedPaths);
          expect(index.entryByNodeId.keys.toList(), expectedIds);
          expect(
            expectedPaths.every(
              (p) => identical(index.entryByPath[p], oracle.byPath[p]),
            ),
            isTrue,
          );
          expect(
            expectedIds.every(
              (id) => identical(index.entryByNodeId[id], oracle.byId[id]),
            ),
            isTrue,
          );
          return watch.elapsedMicroseconds;
        }

        run(false);
        run(true);
        final before = <int>[];
        final after = <int>[];
        for (var i = 0; i < 9; i++) {
          for (final compact in i.isEven ? [false, true] : [true, false]) {
            (compact ? after : before).add(run(compact));
          }
        }
        before.sort();
        after.sort();
        // ignore: avoid_print
        print(
          'Loaded replacement siblings=$siblingCount mode=$replacement '
          'before=${before[4] / 1000} after=${after[4] / 1000} '
          'speedup=${before[4] / after[4]}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test('compact bulk removal preserves survivor order and latent bindings', () {
    final removed = [for (var i = 0; i < 400; i++) entry('a/file-$i')];
    final nested = [for (var i = 0; i < 200; i++) entry('a/nested/file-$i')];
    final stable = [for (var i = 0; i < 20; i++) entry('z/file-$i')];
    final initial = projection(
      [
        children('z', stable),
        children('', [
          entry('z', directory: true),
          entry('a', directory: true),
        ]),
        children('a/nested', nested),
        children('a', [entry('a/nested', directory: true), ...removed]),
      ],
      bindings: [
        binding('z'),
        binding('a'),
        binding('a/nested'),
        for (final row in [...removed, ...nested, ...stable])
          if (!row.relativePath.endsWith('-3')) binding(row.relativePath),
        binding('a/latent'),
      ],
    );
    final firstCases = [
      delta(
        removed: ['a/nested', 'a', 'missing', 'a'],
        removedBindings: [
          'path:a/file-0',
          'path:a/nested/file-0',
          'path:z/file-0',
          'path:a/file-0',
          'unknown',
        ],
      ),
      delta(
        removed: ['a', 'a/nested'],
        changed: [
          children('', [
            entry('z', directory: true),
            entry('new', directory: true),
          ]),
          children('new', [entry('new/file')]),
        ],
        bindings: [binding('new'), binding('new/file'), binding('z/file-3')],
        removedBindings: ['path:a', 'path:a/nested', 'path:a/file-0'],
      ),
      delta(
        removed: ['', 'a', 'a/nested', 'z'],
        removedBindings: ['path:a/file-0', 'path:z/file-0'],
      ),
      delta(
        removed: ['a', 'a/nested'],
        changed: [
          children('a', [entry('a/file-1', revision: 2), entry('a/latent')]),
        ],
        bindings: [binding('a/file-3'), binding('a/latent')],
      ),
      delta(
        removed: ['a', 'a/nested'],
        bindings: [binding('z/file-1', id: 'alias')],
      ),
      delta(removed: ['z']),
      delta(removed: ['unknown', 'unknown']),
    ];
    for (final first in firstCases) {
      final old = WorkspaceExplorerProjectionIndex(compactBulkRemoval: false)
        ..replace(initial);
      final next = WorkspaceExplorerProjectionIndex()..replace(initial);
      final oracle = FullIndex(initial);
      final oldWatch = next.loadedDirectoryPaths;
      final originalStable = next.childrenByDirectory['z'];
      void compare() {
        expectParity(next, oracle);
        expect(next.entryByPath.keys.toList(), old.entryByPath.keys.toList());
        expect(
          next.entryByNodeId.keys.toList(),
          old.entryByNodeId.keys.toList(),
        );
        expect(
          next.childrenByDirectory.keys.toList(),
          old.childrenByDirectory.keys.toList(),
        );
        expect(next.loadedDirectoryPaths, old.loadedDirectoryPaths);
        expect(
          next.boundNodeIdsForPaths({
            'z/file-1',
            'a/file-1',
            'a/latent',
          }).toList(),
          old.boundNodeIdsForPaths({
            'z/file-1',
            'a/file-1',
            'a/latent',
          }).toList(),
        );
        for (final path in next.entryByPath.keys) {
          expect(next.entryByPath[path], same(old.entryByPath[path]));
        }
      }

      old.apply(first);
      next.apply(first);
      oracle.apply(first);
      compare();
      expect(oldWatch, {'', 'a', 'a/nested', 'z'});
      if (!first.removedDirectoryPaths.contains('z')) {
        expect(next.childrenByDirectory['z'], same(originalStable));
      }
      for (final update in [
        delta(
          changed: [
            children('a', [
              entry('a/nested', directory: true),
              ...removed,
              entry('a/latent'),
            ]),
            children('a/nested', nested),
          ],
        ),
        delta(bindings: [binding('a/file-0'), binding('a/file-3')]),
        delta(removed: ['a', 'a/nested']),
      ]) {
        old.apply(update);
        next.apply(update);
        oracle.apply(update);
        compare();
      }
    }
  });

  test(
    'benchmark compact Explorer bulk directory removal',
    () {
      final folders = [for (var i = 0; i < 200; i++) 'dir-$i'];
      final dirs = [
        children('', [for (final p in folders) entry(p, directory: true)]),
        for (final p in folders)
          children(p, [for (var i = 0; i < 200; i++) entry('$p/file-$i')]),
      ];
      final initial = projection(dirs);
      for (final (count, replaceRoot, removeBindings) in [
        (200, true, true),
        (198, true, true),
        (180, true, true),
        (160, false, false),
        (20, false, true),
      ]) {
        final removed = folders.take(count).toSet();
        final update = delta(
          removed: removed.toList(),
          changed: [
            if (replaceRoot)
              children('', [
                for (final p in folders.skip(count)) entry(p, directory: true),
              ]),
          ],
          removedBindings: [
            if (removeBindings)
              for (final dir in dirs)
                if (removed.contains(dir.relativePath))
                  for (final row in dir.children) 'path:${row.relativePath}',
            if (replaceRoot)
              for (final path in removed) 'path:$path',
          ],
        );
        final oracle = FullIndex(initial)..apply(update);
        final baseline =
            WorkspaceExplorerProjectionIndex(compactBulkRemoval: false)
              ..replace(initial)
              ..apply(update);
        final expectedPaths = baseline.entryByPath.keys.toList();
        final expectedIds = baseline.entryByNodeId.keys.toList();
        int run(bool compact) {
          final index = WorkspaceExplorerProjectionIndex(
            compactBulkRemoval: compact,
          )..replace(initial);
          final watch = Stopwatch()..start();
          index.apply(update);
          watch.stop();
          expect(index.entryByPath.keys.toList(), expectedPaths);
          expect(index.entryByNodeId.keys.toList(), expectedIds);
          expect(index.entryByPath.length, oracle.byPath.length);
          expect(
            expectedIds.every(
              (id) => identical(index.entryByNodeId[id], oracle.byId[id]),
            ),
            isTrue,
          );
          return watch.elapsedMicroseconds;
        }

        run(false);
        run(true);
        final before = <int>[];
        final after = <int>[];
        for (var i = 0; i < 9; i++) {
          for (final compact in i.isEven ? [false, true] : [true, false]) {
            (compact ? after : before).add(run(compact));
          }
        }
        before.sort();
        after.sort();
        // ignore: avoid_print
        print(
          'Bulk removal directories=$count root=$replaceRoot bindings=$removeBindings '
          'before=${before[4] / 1000} after=${after[4] / 1000} '
          'speedup=${before[4] / after[4]}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test('compact binding deltas preserve order, aliases and latent entries', () {
    final rows = [for (var i = 0; i < 2000; i++) entry('a/file-$i')];
    final initial = projection(
      [
        children('', [
          entry('a', directory: true),
          entry('b', directory: true),
        ]),
        children('a', rows),
        children('b', [entry('b/stable')]),
      ],
      bindings: [
        binding('b/stable'),
        binding('a/file-1'),
        binding('a/file-3'),
        binding('a/latent'),
      ],
    );
    final cases = [
      delta(
        bindings: [
          binding('a/file-3'),
          binding('a/file-4'),
          binding('a/file-4'),
          binding('a/missing'),
          binding('a/file-1'),
        ],
        removedBindings: ['path:a/file-1', 'path:a/file-1', 'path:b/stable'],
      ),
      delta(
        bindings: [
          binding('a/file-4'),
          binding('a/file-2', id: 'alias'),
          binding('a/file-1'),
          binding('a/missing', id: 'alias'),
          binding('a/file-3', id: 'path:a/file-1'),
        ],
        removedBindings: ['path:a/file-3'],
      ),
      delta(
        bindings: [
          binding('a/file-2', id: 'alias'),
          binding('a/file-3', id: 'alias'),
          binding('a/file-9'),
        ],
      ),
      delta(
        bindings: [
          binding('a/missing', id: 'path:a/file-1'),
          binding('a/file-1'),
        ],
      ),
      delta(removedBindings: ['path:a/file-3', 'path:a/latent', 'unknown']),
      delta(),
    ];
    for (final first in cases) {
      final old = WorkspaceExplorerProjectionIndex(compactBindingDeltas: false)
        ..replace(initial);
      final next = WorkspaceExplorerProjectionIndex()..replace(initial);
      final oracle = FullIndex(initial);
      final watch = next.loadedDirectoryPaths;
      final original = next.childrenByDirectory['a'];
      void compare() {
        expectParity(next, oracle);
        expect(next.entryByPath.keys.toList(), old.entryByPath.keys.toList());
        expect(
          next.entryByNodeId.keys.toList(),
          old.entryByNodeId.keys.toList(),
        );
        expect(
          next.childrenByDirectory.keys.toList(),
          old.childrenByDirectory.keys.toList(),
        );
        expect(
          next.boundNodeIdsForPaths({
            'a/file-1',
            'a/file-2',
            'a/file-3',
          }).toList(),
          old.boundNodeIdsForPaths({
            'a/file-1',
            'a/file-2',
            'a/file-3',
          }).toList(),
        );
      }

      next.apply(first);
      old.apply(first);
      oracle.apply(first);
      compare();
      expect(next.loadedDirectoryPaths, same(watch));
      expect(next.childrenByDirectory['a'], same(original));
      for (final update in [
        delta(bindings: [binding('b/stable'), binding('a/latent')]),
        delta(
          changed: [
            children('a', [...rows, entry('a/latent'), entry('a/missing')]),
          ],
        ),
        delta(removed: ['a']),
        delta(changed: [children('a', rows)]),
      ]) {
        next.apply(update);
        old.apply(update);
        oracle.apply(update);
        compare();
      }
      next.replace(initial);
      old.replace(initial);
      next.apply(cases.first);
      old.apply(cases.first);
      expect(next.entryByNodeId.keys.toList(), old.entryByNodeId.keys.toList());
    }
  });

  test(
    'benchmark compact Explorer binding-only deltas',
    () {
      final rows = [for (var i = 0; i < 40000; i++) entry('a/file-$i')];
      final initial = projection(
        [
          children('', [entry('a', directory: true)]),
          children('a', rows),
        ],
        bindings: [
          binding('a'),
          for (var i = 0; i < rows.length; i += 2)
            binding(rows[i].relativePath),
        ],
      );
      for (final (batchSize, removeExisting) in [
        (40000, false),
        (40000, true),
        (4000, true),
      ]) {
        final update = delta(
          bindings: [
            for (var i = batchSize - 1; i >= 0; i--)
              binding(rows[i].relativePath),
            binding('a/missing'),
          ],
          removedBindings: [
            if (removeExisting)
              for (var i = 0; i < batchSize; i += 2)
                'path:${rows[i].relativePath}',
          ],
        );
        final oracle = FullIndex(initial)..apply(update);
        final baseline =
            WorkspaceExplorerProjectionIndex(compactBindingDeltas: false)
              ..replace(initial)
              ..apply(update);
        final expectedIds = baseline.entryByNodeId.keys.toList();
        int run(bool compact) {
          final index = WorkspaceExplorerProjectionIndex(
            compactBindingDeltas: compact,
          )..replace(initial);
          final watch = Stopwatch()..start();
          index.apply(update);
          watch.stop();
          expect(index.entryByNodeId.keys.toList(), expectedIds);
          expect(index.entryByPath.length, oracle.byPath.length);
          expect(
            expectedIds.every(
              (id) => identical(index.entryByNodeId[id], oracle.byId[id]),
            ),
            isTrue,
          );
          return watch.elapsedMicroseconds;
        }

        run(false);
        run(true);
        final before = <int>[];
        final after = <int>[];
        for (var i = 0; i < 9; i++) {
          for (final compact in i.isEven ? [false, true] : [true, false]) {
            (compact ? after : before).add(run(compact));
          }
        }
        before.sort();
        after.sort();
        // ignore: avoid_print
        print(
          'Binding delta batch=$batchSize remove=$removeExisting '
          'before=${before[4] / 1000} after=${after[4] / 1000} '
          'speedup=${before[4] / after[4]}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'compact replacement preserves sorted indexes and subsequent deltas',
    () {
      final rows = [entry('a/z'), entry('a/a'), entry('a/unbound')];
      final dirs = [
        children('b', [entry('b/file')]),
        children('', [
          entry('b', directory: true),
          entry('a', directory: true),
        ]),
        children('a', rows),
      ];
      final canonical = [
        binding('a'),
        binding('a/a'),
        binding('a/missing'),
        binding('a/z'),
        binding('b'),
        binding('b/file'),
      ];
      final cases = [
        projection(dirs, bindings: canonical),
        projection(
          dirs.reversed.toList(),
          bindings: canonical.reversed.toList(),
        ),
        projection(
          dirs,
          bindings: [
            ...canonical,
            binding('a/a'),
            binding('a/z', id: 'alias'),
            binding('a/a', id: 'alias'),
          ],
        ),
        projection(
          dirs,
          bindings: [
            binding('a/z', id: 'alias'),
            binding('a/a', id: 'alias'),
            ...canonical,
          ],
        ),
        projection([
          ...dirs,
          children('a', [entry('a/a'), entry('a/a', revision: 9)]),
        ]),
        projection([
          children('a', [entry('b/file', revision: 9)]),
          ...dirs,
        ]),
        projection([
          ...dirs,
          children('c', [entry('b/file', revision: 9)]),
        ]),
        projection([
          ...dirs,
          children('a/..', [entry('a/../file')]),
        ]),
        projection(
          [
            ...dirs,
            children('unicode', [
              entry('unicode/\uE000'),
              entry('unicode/\u{10000}'),
            ]),
          ],
          bindings: [
            ...canonical,
            binding('unicode/\uE000'),
            binding('unicode/\u{10000}'),
          ],
        ),
        projection([]),
      ];
      final old = WorkspaceExplorerProjectionIndex(compactReplacement: false);
      final next = WorkspaceExplorerProjectionIndex();
      for (final initial in cases) {
        final previousWatch = next.loadedDirectoryPaths;
        final previousPaths = previousWatch.toList();
        old.replace(initial);
        next.replace(initial);
        final oracle = FullIndex(initial);
        void compare() {
          expectParity(next, oracle);
          expect(
            next.childrenByDirectory.keys.toList(),
            old.childrenByDirectory.keys.toList(),
          );
          expect(next.entryByPath.keys.toList(), old.entryByPath.keys.toList());
          expect(
            next.entryByNodeId.keys.toList(),
            old.entryByNodeId.keys.toList(),
          );
          for (final path in next.entryByPath.keys) {
            expect(next.entryByPath[path], same(old.entryByPath[path]));
            expect(
              next.firstBoundNodeIdForPath(path),
              old.firstBoundNodeIdForPath(path),
            );
          }
          expect(next.loadedDirectoryPaths, old.loadedDirectoryPaths);
        }

        compare();
        expect(previousWatch.toList(), previousPaths);
        for (final update in [
          delta(bindings: [binding('a/unbound')]),
          delta(
            changed: [
              children('a', [
                entry('a/z', revision: 2),
                entry('a/a'),
                entry('a/missing'),
              ]),
            ],
          ),
          delta(removed: ['a'], removedBindings: ['path:a/z']),
        ]) {
          old.apply(update);
          next.apply(update);
          oracle.apply(update);
          compare();
        }
      }
    },
  );

  test(
    'benchmark compact full Explorer projection replacement',
    () {
      for (final (folders, files, sorted) in [
        (1, 40000, true),
        (16, 2500, true),
        (200, 200, true),
        (16, 2500, false),
      ]) {
        final paths = [for (var i = 0; i < folders; i++) 'dir-$i'];
        final directories = [
          children('', [
            for (final path in paths) entry(path, directory: true),
          ]),
          for (final path in paths)
            children(path, [
              for (var i = 0; i < files; i++) entry('$path/file-$i'),
            ]),
        ];
        final bindings = [
          for (final dir in directories)
            for (final row in dir.children) binding(row.relativePath),
          binding('not-loaded/file'),
        ];
        if (sorted) bindings.sort((a, b) => a.nodeId.compareTo(b.nodeId));
        final value = projection(
          directories.reversed.toList(),
          bindings: bindings,
        );
        final expected = FullIndex(value);
        final expectedPaths = expected.byPath.keys.toList();
        final expectedIds = expected.byId.keys.toList();

        int run(bool compact) {
          final index = WorkspaceExplorerProjectionIndex(
            compactReplacement: compact,
          );
          final watch = Stopwatch()..start();
          index.replace(value);
          watch.stop();
          expect(index.entryByPath.keys.toList(), expectedPaths);
          expect(index.entryByNodeId.keys.toList(), expectedIds);
          expect(
            expectedPaths.every(
              (p) => identical(index.entryByPath[p], expected.byPath[p]),
            ),
            isTrue,
          );
          expect(
            expectedIds.every(
              (id) => identical(index.entryByNodeId[id], expected.byId[id]),
            ),
            isTrue,
          );
          return watch.elapsedMicroseconds;
        }

        run(false);
        run(true);
        final before = <int>[];
        final after = <int>[];
        for (var i = 0; i < 9; i++) {
          for (final compact in i.isEven ? [false, true] : [true, false]) {
            (compact ? after : before).add(run(compact));
          }
        }
        before.sort();
        after.sort();
        // ignore: avoid_print
        print(
          'Full entry index folders=$folders files=${folders * files} '
          'sorted=$sorted before=${before[4] / 1000} '
          'after=${after[4] / 1000} speedup=${before[4] / after[4]}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );
  test(
    'large appended directory resolves latent and new bindings in child order',
    () {
      final initial = projection(
        [
          children('', [
            entry('a', directory: true),
            entry('b', directory: true),
          ]),
          children('b', [entry('b/stable'), entry('b/unbound')]),
        ],
        bindings: [
          binding('a'),
          binding('b'),
          binding('b/stable'),
          binding('a/file-3'),
        ],
      );
      final old = WorkspaceExplorerProjectionIndex(
        compactAppendedDirectories: false,
      )..replace(initial);
      final next = WorkspaceExplorerProjectionIndex()..replace(initial);
      final oracle = FullIndex(initial);
      final originalWatch = next.loadedDirectoryPaths;
      final originalSibling = next.childrenByDirectory['b'];
      final originalRow = next.entryByPath['b/stable'];
      final rows = [for (var i = 0; i < 2000; i++) entry('a/file-$i')];
      final updates = [
        delta(
          changed: [children('a', rows)],
          bindings: [
            for (final row in rows.reversed)
              if (row.relativePath != 'a/file-3' &&
                  row.relativePath != 'a/file-4')
                binding(row.relativePath),
            binding('a/file-7'),
            binding('a/missing'),
          ],
        ),
        delta(
          bindings: [binding('a/file-4')],
          removedBindings: ['path:a/file-7'],
        ),
        delta(
          changed: [
            children('a', [
              for (final row in rows)
                if (row.relativePath == 'a/file-3')
                  entry(row.relativePath, revision: 2)
                else
                  row,
              entry('a/missing'),
            ]),
          ],
        ),
        delta(removed: ['a']),
        delta(changed: [children('a', rows)]),
      ];
      for (final update in updates) {
        old.apply(update);
        next.apply(update);
        oracle.apply(update);
        expectParity(next, oracle);
        expect(next.entryByPath.keys.toList(), old.entryByPath.keys.toList());
        expect(
          next.entryByNodeId.keys.toList(),
          old.entryByNodeId.keys.toList(),
        );
        expect(
          next.childrenByDirectory.keys.toList(),
          old.childrenByDirectory.keys.toList(),
        );
        expect(next.childrenByDirectory['b'], same(originalSibling));
        expect(next.entryByPath['b/stable'], same(originalRow));
      }
      expect(originalWatch, {'', 'b'});
      expect(next.loadedDirectoryPaths, {'', 'b', 'a'});
      expect(next.entryByNodeId['path:a/file-3'], same(rows[3]));
      expect(next.entryByNodeId['path:a/file-4'], same(rows[4]));
      expect(next.entryByNodeId['path:a/file-7'], isNull);
      expect(next.entryByNodeId['path:a/missing'], isNull);
      expect(next.entryByNodeId['path:b/unbound'], isNull);
    },
  );

  test(
    'large appended directory falls back without losing existing index entries',
    () {
      final initial = projection(
        [
          children('', [
            entry('a', directory: true),
            entry('b', directory: true),
          ]),
          children('b', [entry('b/stable'), entry('b/unbound')]),
        ],
        bindings: [binding('a'), binding('b'), binding('b/stable')],
      );
      final rows = [for (var i = 0; i < 65; i++) entry('a/file-$i')];
      final cases = [
        delta(
          changed: [
            children('a', [...rows, entry('a/file-2', revision: 2)]),
          ],
        ),
        delta(
          changed: [
            children('a', [...rows, entry('b/stable', revision: 9)]),
          ],
        ),
        delta(
          changed: [
            children('a', [...rows, entry('a/nested/file')]),
          ],
        ),
        delta(
          changed: [
            children('a', [...rows, entry('a/..')]),
          ],
        ),
        delta(
          changed: [children('a', rows)],
          bindings: [binding('b/unbound'), binding('a/file-0')],
        ),
        delta(
          changed: [children('a', rows)],
          bindings: [binding('a/file-0', id: 'alias')],
        ),
        delta(
          changed: [children('a', rows)],
          removedBindings: ['path:b/stable'],
        ),
        delta(changed: [children('a', rows)], removed: ['b']),
        delta(
          changed: [
            children('a', rows),
            children('b', [entry('b/changed')]),
          ],
        ),
        delta(changed: [children('a', rows.take(64).toList())]),
        delta(
          changed: [
            children('a/..', [
              for (var i = 0; i < 65; i++) entry('a/../file-$i'),
            ]),
          ],
        ),
      ];
      for (final initialUpdate in cases) {
        final old = WorkspaceExplorerProjectionIndex(
          compactAppendedDirectories: false,
        )..replace(initial);
        final next = WorkspaceExplorerProjectionIndex()..replace(initial);
        final oracle = FullIndex(initial);
        final watch = next.loadedDirectoryPaths;
        for (final update in [
          initialUpdate,
          delta(bindings: [binding('a/file-1'), binding('b/unbound')]),
          delta(removed: ['a', 'a/..']),
        ]) {
          old.apply(update);
          next.apply(update);
          oracle.apply(update);
          expectParity(next, oracle);
          expect(next.entryByPath.keys.toList(), old.entryByPath.keys.toList());
          expect(
            next.entryByNodeId.keys.toList(),
            old.entryByNodeId.keys.toList(),
          );
          expect(
            next.childrenByDirectory.keys.toList(),
            old.childrenByDirectory.keys.toList(),
          );
        }
        expect(watch, {'', 'b'});
      }
    },
  );

  test(
    'benchmark compact appended Explorer directory index',
    () {
      for (final (folders, files) in [(1, 40000), (16, 2500), (200, 200)]) {
        final paths = [for (var i = 0; i < folders; i++) 'dir-$i'];
        final initial = projection([
          children('', [
            for (final path in paths) entry(path, directory: true),
            entry('stable', directory: true),
          ]),
          children('stable', [
            for (var i = 0; i < 1000; i++) entry('stable/file-$i'),
          ]),
        ]);
        final updates = [
          for (final path in paths)
            delta(
              changed: [
                children(path, [
                  for (var i = 0; i < files; i++) entry('$path/file-$i'),
                ]),
              ],
              bindings: [
                for (var i = 0; i < files; i++) binding('$path/file-$i'),
              ]..sort((a, b) => a.nodeId.compareTo(b.nodeId)),
            ),
        ];
        final expected = <String, native.WorkspaceFileEntry>{
          for (final dir in initial.directories)
            for (final row in dir.children) row.relativePath: row,
          for (final update in updates)
            for (final row in update.changedDirectories.single.children)
              row.relativePath: row,
        };
        final expectedPaths = expected.keys.toList();
        final expectedIds = [
          ...FullIndex(initial).byId.keys,
          for (final update in updates)
            for (final row in update.changedDirectories.single.children)
              'path:${row.relativePath}',
        ];
        int run(bool compact) {
          final index = WorkspaceExplorerProjectionIndex(
            compactAppendedDirectories: compact,
          )..replace(initial);
          final watch = Stopwatch()..start();
          for (final update in updates) {
            index.apply(update);
            // Mirror the watcher registration membership publication.
            index.loadedDirectoryPaths;
          }
          watch.stop();
          expect(index.entryByPath.keys.toList(), expectedPaths);
          expect(index.entryByNodeId.keys.toList(), expectedIds);
          expect(
            expectedPaths.every(
              (p) =>
                  identical(index.entryByPath[p], expected[p]) &&
                  identical(index.entryByNodeId['path:$p'], expected[p]),
            ),
            isTrue,
          );
          expect(index.loadedDirectoryPaths.length, folders + 2);
          return watch.elapsedMicroseconds;
        }

        run(false);
        run(true);
        final before = <int>[];
        final after = <int>[];
        for (var i = 0; i < 7; i++) {
          for (final compact in i.isEven ? [false, true] : [true, false]) {
            (compact ? after : before).add(run(compact));
          }
        }
        before.sort();
        after.sort();
        // ignore: avoid_print
        print(
          'Appended entry index folders=$folders files=${folders * files} before=${before[3] / 1000} after=${after[3] / 1000} speedup=${before[3] / after[3]}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  test(
    'compact initial index preserves order, missing bindings and late entries',
    () {
      final old = WorkspaceExplorerProjectionIndex(compactInitial: false);
      final next = WorkspaceExplorerProjectionIndex();
      final oracle = FullIndex(projection([]));
      final first = delta(
        changed: [
          children('z', [
            entry('z/last'),
            entry('z/first'),
            entry('z/unbound'),
          ]),
          children('', [
            entry('z', directory: true),
            entry('a', directory: true),
          ]),
          children('a', [entry('a/file')]),
        ],
        bindings: [
          binding('a/file'),
          binding('z/first'),
          binding('z'),
          binding('z/last'),
          binding('z/first'),
          binding('missing/file'),
          binding('a'),
        ],
      );
      final empty = next.loadedDirectoryPaths;
      final updates = [
        first,
        delta(
          changed: [
            children('missing', [entry('missing/file')]),
          ],
        ),
        delta(
          bindings: [binding('z/unbound')],
          removedBindings: ['path:z/first'],
        ),
        delta(
          changed: [
            children('z', [entry('z/last', revision: 2), entry('z/unbound')]),
          ],
          removedBindings: ['path:z/first'],
        ),
        delta(removed: ['missing']),
        delta(
          changed: [
            children('missing', [entry('missing/file', revision: 2)]),
          ],
        ),
        delta(bindings: [binding('z/last', id: 'alias')]),
      ];
      for (final update in updates) {
        old.apply(update);
        next.apply(update);
        oracle.apply(update);
        expectParity(next, oracle);
        expect(next.entryByPath.keys.toList(), old.entryByPath.keys.toList());
        expect(
          next.entryByNodeId.keys.toList(),
          old.entryByNodeId.keys.toList(),
        );
        expect(
          next.childrenByDirectory.keys.toList(),
          old.childrenByDirectory.keys.toList(),
        );
        for (final path in next.entryByPath.keys) {
          expect(next.entryByPath[path], same(old.entryByPath[path]));
        }
      }
      expect(empty, isEmpty);
      expect(next.loadedDirectoryPaths, {'', 'z', 'a', 'missing'});
      expect(next.entryByNodeId['path:missing/file']!.size, BigInt.from(2));
      expect(next.boundNodeIdsForPaths({'z/last'}).toList(), [
        'alias',
        'path:z/last',
      ]);
      next.clear();
      old.clear();
      final snapshot = next.loadedDirectoryPaths;
      final emptyRoot = delta(changed: [children('', [])]);
      next.apply(emptyRoot);
      old.apply(emptyRoot);
      expect(snapshot, isEmpty);
      expect(next.loadedDirectoryPaths, {''});
      expect(next.entryByPath, isEmpty);
      expect(next.loadedDirectoryPaths, old.loadedDirectoryPaths);
    },
  );

  test('compact initial index rejects malformed or overlapping candidates', () {
    final invalid = [
      delta(
        changed: [
          children('', [entry('root.txt')]),
          children('a', [
            entry('a/duplicate'),
            entry('a/duplicate', revision: 2),
          ]),
        ],
        bindings: [binding('root.txt'), binding('a/duplicate')],
      ),
      delta(
        changed: [
          children('', [entry('root.txt'), entry('a/file', revision: 2)]),
          children('a', [entry('a/file', revision: 3)]),
        ],
        bindings: [binding('root.txt'), binding('a/file')],
      ),
      delta(
        changed: [
          children('a', [entry('a/old')]),
          children('a', [entry('a/new')]),
        ],
        bindings: [binding('a/old'), binding('a/new')],
      ),
      delta(
        changed: [
          children('a/..', [entry('a/../file')]),
        ],
        bindings: [binding('a/../file')],
      ),
      delta(
        changed: [
          children('', [entry('root.txt')]),
        ],
        bindings: [
          binding('root.txt'),
          binding('root.txt', id: 'custom'),
        ],
      ),
      delta(
        changed: [
          children('', [entry('root.txt')]),
        ],
        removed: [''],
        bindings: [binding('root.txt')],
      ),
      delta(
        changed: [
          children('', [entry('root.txt')]),
        ],
        removedBindings: ['path:root.txt'],
        bindings: [binding('root.txt')],
      ),
    ];
    for (final initial in invalid) {
      final old = WorkspaceExplorerProjectionIndex(compactInitial: false);
      final next = WorkspaceExplorerProjectionIndex();
      final oracle = FullIndex(projection([]));
      final retained = next.loadedDirectoryPaths;
      for (final update in [
        initial,
        delta(
          changed: [
            children('later', [entry('later/file')]),
          ],
          bindings: [binding('later/file')],
        ),
        delta(removed: ['a', 'a/..', 'later']),
      ]) {
        old.apply(update);
        next.apply(update);
        oracle.apply(update);
        expectParity(next, oracle);
        expect(
          next.entryByNodeId.keys.toList(),
          old.entryByNodeId.keys.toList(),
        );
        expect(next.entryByPath.keys.toList(), old.entryByPath.keys.toList());
        expect(
          next.childrenByDirectory.keys.toList(),
          old.childrenByDirectory.keys.toList(),
        );
      }
      expect(retained, isEmpty);
    }
  });

  test('compact initial index does not discard existing latent bindings', () {
    final old = WorkspaceExplorerProjectionIndex(compactInitial: false);
    final next = WorkspaceExplorerProjectionIndex();
    final oracle = FullIndex(projection([]));
    for (final update in [
      delta(bindings: [binding('late/file')]),
      delta(
        changed: [
          children('late', [entry('late/file')]),
        ],
      ),
      delta(removed: ['late']),
      delta(
        changed: [
          children('late', [entry('late/file', revision: 2)]),
        ],
      ),
    ]) {
      old.apply(update);
      next.apply(update);
      oracle.apply(update);
      expectParity(next, oracle);
      expect(next.entryByNodeId.keys.toList(), old.entryByNodeId.keys.toList());
    }
    expect(next.entryByNodeId['path:late/file']!.size, BigInt.from(2));
  });

  test(
    'benchmark compact initial Explorer entry index',
    () {
      for (final (folders, files) in [(1, 40000), (2000, 20)]) {
        final dirs = folders == 1
            ? [
                children('', [
                  for (var i = 0; i < files; i++) entry('file-$i'),
                ]),
              ]
            : [
                children('', [
                  for (var i = 0; i < folders; i++)
                    entry('dir-$i', directory: true),
                ]),
                for (var i = 0; i < folders; i++)
                  children('dir-$i', [
                    for (var j = 0; j < files; j++) entry('dir-$i/file-$j'),
                  ]),
              ];
        final bindings = [
          for (final dir in dirs)
            for (final row in dir.children) binding(row.relativePath),
        ]..sort((a, b) => a.nodeId.compareTo(b.nodeId));
        final initial = delta(changed: dirs, bindings: bindings);
        final expectedPaths = [
          for (final dir in dirs)
            for (final row in dir.children) row.relativePath,
        ];
        final expectedIds = expectedPaths.map((p) => 'path:$p').toList();
        final expectedEntries = {
          for (final dir in dirs)
            for (final row in dir.children) row.relativePath: row,
        };
        int run(bool compact) {
          final index = WorkspaceExplorerProjectionIndex(
            compactInitial: compact,
          );
          final clock = Stopwatch()..start();
          index.apply(initial);
          final watched = index.loadedDirectoryPaths;
          clock.stop();
          expect(watched.length, dirs.length);
          expect(index.entryByPath.keys.toList(), expectedPaths);
          expect(index.entryByNodeId.keys.toList(), expectedIds);
          expect(
            expectedPaths.every(
              (p) =>
                  identical(index.entryByPath[p], expectedEntries[p]) &&
                  identical(index.entryByNodeId['path:$p'], expectedEntries[p]),
            ),
            isTrue,
          );
          return clock.elapsedMicroseconds;
        }

        run(false);
        run(true);
        final before = <int>[];
        final after = <int>[];
        for (var i = 0; i < 7; i++) {
          for (final compact in i.isEven ? [false, true] : [true, false]) {
            (compact ? after : before).add(run(compact));
          }
        }
        before.sort();
        after.sort();
        // ignore: avoid_print
        print(
          'Initial entry index folders=$folders files=${folders * files} entries=${bindings.length} before=${before[3] / 1000} after=${after[3] / 1000} speedup=${before[3] / after[3]}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

  test(
    'profile decoded directory updates through tree publication',
    () async {
      final service = WorkspaceFileService();
      addTearDown(service.dispose);
      const root = 'workspace-root';
      String id(String path) => 'path:$path';
      tree.TreeNode node(
        native.WorkspaceFileEntry row,
        String parent, {
        List<String> childIds = const [],
      }) => tree.TreeNode(
        id: id(row.relativePath),
        name: row.name,
        type: row.kind == native.WorkspaceFileKind.directory
            ? tree.NodeType.folder
            : tree.NodeType.file,
        parentId: parent,
        virtualPath: '/${row.relativePath}',
        entryId: id(row.relativePath),
        childIds: childIds,
      );
      final clean = GitExplorerStatusSnapshot({});
      for (final shape in [(2000, 20, 120), (1, 40000, 12)]) {
        final (folders, files, batches) = shape;
        final paths = [for (var i = 0; i < folders; i++) 'dir-$i'];
        final initial = projection([
          children('', [
            for (final path in paths) entry(path, directory: true),
          ]),
          for (final path in paths)
            children(path, [
              for (var i = 0; i < files; i++) entry('$path/file-$i'),
            ]),
        ]);
        final seed = <String, tree.TreeNode>{
          root: tree.TreeNode(
            id: root,
            name: root,
            type: tree.NodeType.root,
            parentId: '',
            virtualPath: '/',
            childIds: paths.map(id).toList(),
            isExpanded: true,
          ),
          for (final dir in initial.directories.skip(1)) ...{
            id(dir.relativePath): node(
              entry(dir.relativePath, directory: true),
              root,
              childIds: dir.children.map((r) => id(r.relativePath)).toList(),
            ),
            for (final row in dir.children)
              id(row.relativePath): node(row, id(dir.relativePath)),
          },
        };
        final current = {
          for (final dir in initial.directories) dir.relativePath: dir.children,
        };
        final updates =
            <
              ({
                native.WorkspaceExplorerProjectionDelta delta,
                String? removed,
                native.WorkspaceFileEntry? inserted,
              })
            >[];
        final oracle = FullIndex(initial);
        for (var i = 0; i < batches; i++) {
          final path = paths[i % folders];
          final before = current[path]!;
          final old = before.first;
          final structural = i % 4 == 3;
          final changed = i % 4 != 0;
          final first = structural
              ? entry('$path/renamed-$i', revision: i + 2)
              : changed
              ? entry(old.relativePath, revision: i + 2)
              : old;
          final next = [
            first,
            for (final row in before.skip(1))
              entry(row.relativePath, revision: row.size.toInt()),
          ];
          final update = delta(
            changed: [children(path, next)],
            bindings: structural ? [binding(first.relativePath)] : const [],
            removedBindings: structural ? [id(old.relativePath)] : const [],
          );
          updates.add((
            delta: update,
            removed: structural ? old.relativePath : null,
            inserted: structural ? first : null,
          ));
          current[path] = next;
          oracle.apply(update);
        }
        Map<String, int> run(bool cached) {
          final index = WorkspaceExplorerProjectionIndex()..replace(initial);
          final store = WorkspaceExplorerNodeSnapshots<tree.TreeNode>()
            ..replace(seed.entries);
          final flatten = WorkspaceExplorerFlattenStrategy();
          tree.TreeData data() {
            final result = tree.TreeData(
              nodes: store.snapshot(),
              rootId: root,
              visibleRootId: root,
              omitContainerRowAtRoot: true,
            );
            flatten.prepareUpdate(result, store.takeChangedKeys());
            return result;
          }

          final controller = tree.DirectoryTreeController(
            data: data(),
            flattenStrategy: flatten,
            immutableVisibleRows: true,
            lazyLookupIndexes: true,
          );
          controller.expansions.expandAll(paths.map(id));
          final times = <String, int>{};
          T measure<T>(String name, T Function() work) {
            final watch = Stopwatch()..start();
            final result = work();
            watch.stop();
            times.update(
              name,
              (value) => value + watch.elapsedMicroseconds,
              ifAbsent: () => watch.elapsedMicroseconds,
            );
            return result;
          }

          var watched = cached
              ? index.loadedDirectoryPaths
              : index.childrenByDirectory.keys.toSet();
          try {
            for (final update in updates) {
              final dir = update.delta.changedDirectories.single;
              final rows = measure('git_overlay', () {
                if (cached) {
                  return service.applyGitStatusSnapshot(dir.children, clean);
                }
                // Previous clean-status overlay performs one lookup per row.
                for (var i = 0; i < dir.children.length; i++) {
                  if (clean.statusFor(dir.children[i].relativePath) != null) {
                    throw StateError('Expected an empty Git snapshot');
                  }
                }
                return dir.children;
              });
              final unchanged = measure(
                'no_op_compare',
                () => workspaceExplorerDirectoryChildrenUnchanged(
                  index.childrenByDirectory[dir.relativePath],
                  rows,
                ),
              );
              if (!unchanged) {
                measure('entry_projection', () => index.apply(update.delta));
              }
              measure('watch_membership', () {
                final desired = cached
                    ? index.loadedDirectoryPaths
                    : index.childrenByDirectory.keys.toSet();
                if (!identical(watched, desired)) {
                  if (watched.length != desired.length ||
                      !watched.containsAll(desired)) {
                    throw StateError('Fixture changes directory membership');
                  }
                  watched = desired;
                }
              });
              if (!unchanged && update.inserted != null) {
                measure('tree_publication', () {
                  final inserted = update.inserted!;
                  store.remove(id(update.removed!));
                  store.put(
                    id(inserted.relativePath),
                    node(inserted, id(dir.relativePath)),
                  );
                  store.put(
                    id(dir.relativePath),
                    node(
                      entry(dir.relativePath, directory: true),
                      root,
                      childIds: dir.children
                          .map((r) => id(r.relativePath))
                          .toList(),
                    ),
                  );
                  controller.rebuild(data());
                });
              }
            }
            expectParity(index, oracle);
            expect(controller.visibleNodes.map((r) => r.id), [
              for (final path in paths) ...[
                id(path),
                for (final row in current[path]!) id(row.relativePath),
              ],
            ]);
            return times;
          } finally {
            controller.dispose();
          }
        }

        run(false);
        run(true);
        final before = <Map<String, int>>[];
        final after = <Map<String, int>>[];
        for (var i = 0; i < 7; i++) {
          for (final cached in i.isEven ? [false, true] : [true, false]) {
            (cached ? after : before).add(run(cached));
          }
        }
        double median(Iterable<int> values) {
          final sorted = values.toList()..sort();
          return sorted[sorted.length ~/ 2] / 1000;
        }

        for (final stage in before.first.keys) {
          final old = median(before.map((s) => s[stage]!));
          final next = median(after.map((s) => s[stage]!));
          // ignore: avoid_print
          print(
            'Decoded pipeline folders=$folders stage=$stage before_ms=$old after_ms=$next',
          );
        }
        final old = median(
          before.map((s) => s.values.fold(0, (a, b) => a + b)),
        );
        final next = median(
          after.map((s) => s.values.fold(0, (a, b) => a + b)),
        );
        // ignore: avoid_print
        print(
          'Decoded pipeline folders=$folders files=${folders * files} batches=$batches before_ms=$old after_ms=$next speedup=${old / next}',
        );
      }
    },
    skip: !const bool.fromEnvironment('ALERA_EXPLORER_BENCHMARK'),
    timeout: const Timeout(Duration(minutes: 10)),
  );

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

  test(
    'watch membership snapshot changes only with loaded directory membership',
    () {
      for (final sparse in [false, true]) {
        final initial = projection([
          children('', [entry('a', directory: true)]),
          children('a', [entry('a/first'), entry('a/last')]),
        ]);
        final actual = WorkspaceExplorerProjectionIndex(sparseMetadata: sparse)
          ..replace(initial);
        final first = actual.loadedDirectoryPaths;
        expect(first, {'', 'a'});
        expect(() => first.add('unexpected'), throwsUnsupportedError);
        actual.apply(
          delta(
            changed: [
              children('a', [entry('a/first', revision: 2), entry('a/last')]),
            ],
          ),
        );
        expect(actual.loadedDirectoryPaths, same(first));
        actual.apply(
          delta(
            changed: [
              children('a', [
                entry('a/first', revision: 2),
                entry('a/renamed'),
              ]),
            ],
            bindings: [binding('a/renamed')],
            removedBindings: ['path:a/last'],
          ),
        );
        expect(actual.loadedDirectoryPaths, same(first));
        actual.apply(
          delta(removed: ['absent'], bindings: [binding('a/first')]),
        );
        expect(actual.loadedDirectoryPaths, same(first));
        actual.apply(delta(changed: [children('empty', [])]));
        final expanded = actual.loadedDirectoryPaths;
        expect(expanded, {'', 'a', 'empty'});
        expect(first, {'', 'a'});
        expect(actual.loadedDirectoryPaths, same(expanded));
        actual.apply(delta(removed: ['a']));
        final removed = actual.loadedDirectoryPaths;
        expect(removed, {'', 'empty'});
        expect(expanded, {'', 'a', 'empty'});
        // Noncanonical fallback must also invalidate on a new directory.
        actual.apply(
          delta(
            changed: [
              children('noncanonical', [entry('outside')]),
            ],
            bindings: [binding('outside', id: 'alias')],
          ),
        );
        expect(actual.loadedDirectoryPaths, {'', 'empty', 'noncanonical'});
        actual.clear();
        final cleared = actual.loadedDirectoryPaths;
        expect(cleared, isEmpty);
        actual.replace(initial);
        expect(actual.loadedDirectoryPaths, first);
        expect(cleared, isEmpty);
      }
    },
  );
}
