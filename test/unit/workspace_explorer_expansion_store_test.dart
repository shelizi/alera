import 'dart:io';

import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/infra/workspace_explorer_expansion_store.dart';
import 'package:flutter_test/flutter_test.dart';

Workspace workspace(String id, {String? path}) => Workspace(
  id: id, projectId: 'project', name: id, path: path ?? '/work/$id',
  createdAt: DateTime.utc(2026), updatedAt: DateTime.utc(2026),
  kind: WorkspaceKind.linked, status: WorkspaceStatus.active,
);

void main() {
  test('Explorer expansion survives a new store and isolates worktrees', () async {
    final dir = await Directory.systemTemp.createTemp('alera-explorer-state-');
    addTearDown(() => dir.delete(recursive: true));
    WorkspaceExplorerExpansionStore open() =>
        WorkspaceExplorerExpansionStore(supportDirectory: () async => dir);
    final a = workspace('a');
    final b = workspace('b');
    final store = open();
    expect(await store.load(a), isNull);
    await store.save(a, ['src', 'src/中文', 'src/中文/inner']);
    expect(await open().load(a), ['src', 'src/中文', 'src/中文/inner']);
    expect(await open().load(b), isNull);
    expect(await open().load(workspace('a', path: '/different')), isNull);
    await store.save(b, ['lib']);
    await store.save(a, []);
    expect(await open().load(a), isEmpty);
    expect(await open().load(b), ['lib']);
  });

  test('Rapid saves preserve latest fold and reject escaping paths', () async {
    final dir = await Directory.systemTemp.createTemp('alera-explorer-state-');
    addTearDown(() => dir.delete(recursive: true));
    final store = WorkspaceExplorerExpansionStore(supportDirectory: () async => dir);
    final a = workspace('a');
    final first = store.save(a, ['src', 'src/inner']);
    final second = store.save(a, ['src/inner', '../outside', '/outside', 'C:/outside', 'src/../bad']);
    await Future.wait([first, second]);
    expect(await store.load(a), ['src/inner']);
  });
}
