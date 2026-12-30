import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_directory_selection.dart';
import 'package:flutter_test/flutter_test.dart';

MobileWorkspaceDirectoryEntry _entry(String path) =>
    MobileWorkspaceDirectoryEntry(
      name: path.split('/').last,
      relativePath: path,
      isDirectory: false,
      sizeBytes: 5,
    );

List<MobileWorkspaceDirectoryEntry> _entries(int count) => [
  for (var i = 0; i < count; i++) _entry('file$i.bin'),
];

void main() {
  test('a selection starts empty or with the item that was held', () {
    final selection = WorkspaceDirectorySelection();
    expect(selection.active, isFalse);

    selection.begin(_entry('a.txt'));
    expect(selection.active, isTrue);
    expect(selection.count, 1);
    selection.begin();
    expect(selection.active, isTrue);
    expect(selection.count, 0);

    selection.toggle(_entry('a.txt'));
    selection.clear();
    expect(selection.active, isFalse);
    expect(selection.count, 0);
  });

  test('a full batch refuses another item but still lets one go', () {
    final items = _entries(maxWorkspaceDirectoryBatch + 1);
    final selection = WorkspaceDirectorySelection()..begin();
    for (final entry in items.take(maxWorkspaceDirectoryBatch)) {
      expect(selection.toggle(entry), isTrue);
    }

    expect(selection.toggle(items.last), isFalse);
    expect(selection.contains(items.last), isFalse);
    expect(selection.toggle(items.first), isTrue);
    expect(selection.count, maxWorkspaceDirectoryBatch - 1);
    expect(selection.toggle(items.last), isTrue);
  });

  test('selecting all fills up to the limit and clears a full selection', () {
    final few = _entries(3);
    final selection = WorkspaceDirectorySelection()..begin(few.last);
    expect(selection.toggleAll(few), isFalse);
    expect(selection.entriesOf(few), few);
    expect(selection.toggleAll(few), isFalse);
    expect(selection.count, 0);
    expect(selection.active, isTrue);

    final many = _entries(maxWorkspaceDirectoryBatch + 1);
    expect(selection.toggleAll(many), isTrue);
    expect(selection.count, maxWorkspaceDirectoryBatch);
    expect(selection.contains(many.last), isFalse);
    expect(selection.toggleAll(many), isFalse);
    expect(selection.count, 0);
  });

  test('a reviewed selection is held only while nothing was changed', () {
    final items = _entries(3);
    final selection = WorkspaceDirectorySelection()..begin(items.first);
    selection.toggle(items[1]);
    final reviewed = selection.entriesOf(items);
    expect(selection.holds(reviewed), isTrue);

    selection.toggle(items.last);
    expect(selection.holds(reviewed), isFalse);
    selection.toggle(items.first);
    expect(selection.holds(reviewed), isFalse);
    selection.toggle(items.last);
    selection.toggle(items.first);
    expect(selection.holds(reviewed), isTrue);
    selection.clear();
    expect(selection.holds(reviewed), isFalse);
  });

  test('an item that left the list is not part of the entries', () {
    final items = _entries(2);
    final selection = WorkspaceDirectorySelection()..begin(items.first);
    selection.toggle(items.last);

    expect(selection.entriesOf([items.last]), [items.last]);
    expect(selection.count, 2);
  });

  test('a batch needs safe and distinct names of one folder', () {
    bool direct(String folder, List<String> paths) =>
        isDirectWorkspaceSelection(folder, paths.map(_entry).toList());
    expect(direct('', ['a.txt', 'b.txt']), isTrue);
    expect(direct('src', ['src/a.txt', 'src/b.txt']), isTrue);
    expect(direct('src', ['src/a.txt', 'lib/b.txt']), isFalse);
    expect(direct('', ['src/a.txt']), isFalse);
    expect(direct('', ['a.txt', 'A.txt']), isFalse);
    expect(direct('', ['..']), isFalse);
  });
}
