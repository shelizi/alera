import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_directory_rename_plan.dart';
import 'package:flutter_test/flutter_test.dart';

MobileWorkspaceDirectoryEntry _entry(String path, {bool folder = false}) =>
    MobileWorkspaceDirectoryEntry(
      name: path.split('/').last,
      relativePath: path,
      isDirectory: folder,
      sizeBytes: 5,
    );

List<WorkspaceRenameItem> _plan(
  List<MobileWorkspaceDirectoryEntry> entries, {
  WorkspaceRenameMode mode = WorkspaceRenameMode.affixes,
  String directory = '',
  Set<String> existing = const {},
  bool keepExtension = true,
  String prefix = '',
  String suffix = '',
  String find = '',
  String replacement = '',
  bool ignoreCase = false,
  int? start = 1,
  int? digits = 2,
}) => planWorkspaceRenames(
  entries: entries,
  directory: directory,
  existing: existing,
  mode: mode,
  keepExtension: keepExtension,
  prefix: prefix,
  suffix: suffix,
  find: find,
  replacement: replacement,
  ignoreCase: ignoreCase,
  start: start,
  digits: digits,
  separator: '_',
);

void main() {
  test('a suffix goes before the extension, but folders have none', () {
    final plan = _plan(
      [_entry('src/a.txt'), _entry('src/v1.0', folder: true)],
      directory: 'src',
      suffix: '-old',
    );
    expect(plan.map((item) => item.destination), [
      'src/a-old.txt',
      'src/v1.0-old',
    ]);
    expect(plan.every((item) => item.problem == null), isTrue);
  });

  test('numbers follow the order and stay in range', () {
    final entries = [_entry('b.txt'), _entry('a.txt')];
    final plan = _plan(entries, mode: WorkspaceRenameMode.numbering, start: 9);
    expect(plan.map((item) => item.name), ['09_b.txt', '10_a.txt']);

    for (final (start, digits) in [(null, 2), (999999, 2), (1, 0), (1, 7)]) {
      final invalid = _plan(
        entries,
        mode: WorkspaceRenameMode.numbering,
        start: start,
        digits: digits,
      );
      expect(invalid.every((item) => item.problem != null), isTrue);
      expect(invalid.any((item) => item.changed), isFalse);
    }
  });

  test('replacement is literal and may ignore case', () {
    final plan = _plan(
      [_entry(r'A.b$1.txt'), _entry('other.txt')],
      mode: WorkspaceRenameMode.replace,
      find: 'a.B',
      replacement: r'$1',
      ignoreCase: true,
    );
    expect(plan.first.name, r'$1$1.txt');
    expect(plan.last.changed, isFalse);
    expect(plan.last.problem, isNull);

    final missing = _plan([_entry('a.txt')], mode: WorkspaceRenameMode.replace);
    expect(missing.single.problem, 'Enter text to find.');
  });

  test('taken, equal, case-only and unsafe names are refused', () {
    String? problem(String prefix, {Set<String> existing = const {}}) => _plan(
      [_entry('a.txt')],
      prefix: prefix,
      existing: {'a.txt', ...existing},
    ).single.problem;
    expect(problem('new-'), isNull);
    expect(problem('new-', existing: {'NEW-A.txt'}), 'Name already exists.');
    expect(problem('x/'), 'Invalid or too long filename.');
    expect(problem('x' * 256), 'Invalid or too long filename.');

    final caseOnly = _plan(
      [_entry('a.txt')],
      mode: WorkspaceRenameMode.replace,
      find: 'a',
      replacement: 'A',
    );
    expect(caseOnly.single.problem, 'Case-only rename is not supported.');

    final merged = _plan(
      [_entry('a1.txt'), _entry('a2.txt')],
      mode: WorkspaceRenameMode.replace,
      find: '1',
      replacement: '2',
      existing: {'a1.txt'},
    );
    expect(
      merged.map((item) => item.problem),
      everyElement('Duplicate destination.'),
    );
  });
}
