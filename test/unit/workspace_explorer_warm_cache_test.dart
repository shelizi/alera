import 'package:alera/src/features/workbench/application/workspace_explorer_projection_index.dart';
import 'package:alera/src/features/workbench/application/workspace_explorer_warm_cache.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter_test/flutter_test.dart';

Workspace workspace(String id) => Workspace(
  id: id,
  projectId: 'project',
  name: id,
  path: '/repo/$id',
  branch: 'main',
  createdAt: DateTime.utc(2026),
  updatedAt: DateTime.utc(2026),
  kind: WorkspaceKind.linked,
  status: WorkspaceStatus.active,
);

WorkspaceExplorerCacheKey key(String id) => workspaceExplorerCacheKey(
  workspace(id),
  WorkspaceExplorerMode.hideIgnored,
  false,
);

WorkspaceExplorerCachedProjection projection({int directories = 1}) =>
    WorkspaceExplorerCachedProjection(
      index: native.WorkspaceExplorerTreeProjection(
        directories: [
          for (var i = 0; i < directories; i++)
            native.WorkspaceExplorerDirectoryChildren(
              relativePath: i == 0 ? '' : 'dir$i',
              children: const [],
            ),
        ],
        nodes: const [],
        entryBindings: const [],
      ),
      nodes: const {},
      expandedPaths: const {},
      selectedPath: null,
    );

void main() {
  test('LRU retains the most recently left workspaces', () {
    final cache = WorkspaceExplorerWarmCache(maxWorkspaces: 2);
    final a = projection();
    final b = projection();
    final c = projection();
    cache.put(key('a'), a);
    cache.put(key('b'), b);
    expect(cache.take(key('a')), same(a));
    cache.put(key('a'), a);
    cache.put(key('c'), c);
    expect(cache.count, 2);
    expect(cache.take(key('b')), isNull);
    expect(cache.take(key('a')), same(a));
    expect(cache.take(key('c')), same(c));
    expect(cache.retainedRecords, 0);
  });

  test('record and string budgets reject oversized snapshots', () {
    final cache = WorkspaceExplorerWarmCache(maxRecords: 3, maxCodeUnits: 100);
    cache.put(key('a'), projection(directories: 2));
    cache.put(key('b'), projection(directories: 2));
    expect(cache.retainedRecords, 2);
    expect(cache.take(key('a')), isNull);
    cache.put(key('b'), projection(directories: 4));
    expect(cache.count, 0);
    cache.put(key('x' * 100), projection());
    expect(cache.count, 0);
  });

  test('branch, mode, host, instance, project and path isolate snapshots', () {
    final cache = WorkspaceExplorerWarmCache();
    final base = workspace('a');
    final snapshot = projection();
    cache.put(key('a'), snapshot);
    for (final other in [
      base.copyWith(branch: 'feature'),
      base.copyWith(hostId: 'remote'),
      base.copyWith(instanceId: 'other-instance'),
      base.copyWith(projectId: 'other-project'),
      base.copyWith(path: '/other'),
      base.copyWith(createdAt: DateTime.utc(2027)),
    ]) {
      expect(
        cache.take(
          workspaceExplorerCacheKey(
            other,
            WorkspaceExplorerMode.hideIgnored,
            false,
          ),
        ),
        isNull,
      );
    }
    expect(
      cache.take(
        workspaceExplorerCacheKey(
          base,
          WorkspaceExplorerMode.hideIgnored,
          true,
        ),
      ),
      isNull,
    );
    expect(cache.take(key('a')), same(snapshot));
  });

  test('expired snapshots are never restored', () {
    var time = DateTime.utc(2026);
    final cache = WorkspaceExplorerWarmCache(
      now: () => time,
      maxAge: const Duration(minutes: 5),
    );
    cache.put(key('a'), projection());
    time = time.add(const Duration(minutes: 5));
    expect(cache.take(key('a')), isNull);
    expect(cache.retainedRecords, 0);
  });

  test('projection snapshot detaches directories and bindings', () {
    final index = WorkspaceExplorerProjectionIndex();
    final children = <native.WorkspaceFileEntry>[];
    index.replace(
      native.WorkspaceExplorerTreeProjection(
        directories: [
          native.WorkspaceExplorerDirectoryChildren(
            relativePath: '',
            children: children,
          ),
        ],
        nodes: const [],
        entryBindings: const [
          native.WorkspaceExplorerEntryBinding(
            nodeId: 'path:a',
            relativePath: 'a',
          ),
        ],
      ),
    );
    final snapshot = index.snapshotForCache();
    index.clear();
    expect(snapshot.directories.single.relativePath, '');
    expect(snapshot.entryBindings.single.relativePath, 'a');
    expect(() => snapshot.directories.clear(), throwsUnsupportedError);
    expect(
      () => snapshot.directories.single.children.clear(),
      throwsUnsupportedError,
    );
    expect(() => snapshot.entryBindings.clear(), throwsUnsupportedError);
  });
}
