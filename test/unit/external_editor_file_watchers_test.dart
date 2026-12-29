import 'package:alera/src/features/workbench/application/external_editor_file_watchers.dart';
import 'package:alera/src/features/workbench/application/workspace_editor_file_watcher.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

class _FakeWatcher implements WorkspaceEditorFileWatcher {
  final updates = <({String folder, Set<String> names})>[];
  bool disposed = false;
  bool fails = false;

  @override
  Future<void> update({
    required String workspacePath,
    required Iterable<String> openRelativePaths,
  }) async {
    updates.add((folder: workspacePath, names: openRelativePaths.toSet()));
    if (fails) throw StateError('folder is gone');
  }

  @override
  Future<void> dispose() async => disposed = true;

  @override
  Object? noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  test('watches each folder once and lets go of closed ones', () async {
    final created = <_FakeWatcher>[];
    final watchers = ExternalEditorFileWatchers(() {
      created.add(_FakeWatcher()..fails = created.isEmpty);
      return created.last;
    });
    final one = p.join('one', 'a.txt');
    final two = p.join('one', 'b.txt');
    final three = p.join('two', 'c.txt');

    await watchers.update(<String>[one, two, three]);
    expect(created, hasLength(2));
    expect(created.first.updates.single.folder, 'one');
    expect(created.first.updates.single.names, <String>{'a.txt', 'b.txt'});

    await watchers.update(<String>[three]);
    expect(created.first.disposed, isTrue);
    expect(created.last.disposed, isFalse);

    await watchers.dispose();
    expect(created.last.disposed, isTrue);
    await watchers.update(<String>[one]);
    expect(created, hasLength(2));
  });
}
