import 'dart:io';

/// Fails when Rust opens a write transaction by hand.
///
/// `RuntimeStore::begin_write` is the one way to do it, so the wait for the
/// write lock can be measured in one place. Test files are not checked.
const _roots = <String>['rust/alera-core/src', 'rust/alera-cli/src'];

/// How many lines of each file may still name the statement, and why.
const _exceptions = <String, (int, String)>{
  'rust/alera-core/src/runtime/store.rs': (1, 'the shared function itself'),
  'rust/alera-core/src/runtime/agent_profile_store.rs': (
    2,
    'commits and rolls back by hand on one connection',
  ),
  'rust/alera-core/src/runtime/room_question_store.rs': (
    3,
    'still to be moved to begin_write',
  ),
  'rust/alera-cli/src/agent_quota/codex_reset_store.rs': (
    1,
    'commits and rolls back by hand on one connection',
  ),
  'rust/alera-cli/src/agent_session_history_fts.rs': (
    3,
    'a database of its own, two writes and one test',
  ),
  'rust/alera-cli/src/terminal_host/history_repository.rs': (
    1,
    'a test inside the file',
  ),
  'rust/alera-cli/src/terminal_host/history_store.rs': (
    1,
    'the shared function of the history database',
  ),
  'rust/alera-cli/src/terminal_host/server/lead_rotation.rs': (
    1,
    'outside alera-core, where begin_write is not visible',
  ),
  'rust/alera-cli/src/terminal_host/server/requests/idempotency_receipts.rs': (
    1,
    'commits and rolls back by hand on one connection',
  ),
  'rust/alera-cli/src/terminal_host/server/requests/runtime_settings_store.rs':
      (1, 'outside alera-core, where begin_write is not visible'),
};

final _statement = RegExp(r'BEGIN\s+IMMEDIATE', caseSensitive: false);

void main() {
  final violations = <String>[];
  for (final root in _roots) {
    final directory = Directory(root);
    if (!directory.existsSync()) {
      violations.add('Missing source folder: $root');
      continue;
    }
    for (final file in directory.listSync(recursive: true).whereType<File>()) {
      final path = file.path.replaceAll(r'\', '/');
      if (!path.endsWith('.rs') || _isTestFile(path)) continue;
      final found = <int>[];
      final lines = file.readAsLinesSync();
      for (var index = 0; index < lines.length; index += 1) {
        final line = lines[index].trimLeft();
        if (!line.startsWith('//') && _statement.hasMatch(line)) {
          found.add(index + 1);
        }
      }
      final allowed = _exceptions[path]?.$1 ?? 0;
      if (found.length > allowed) {
        violations.add(
          '$path opens a write transaction by hand on lines '
          '${found.join(', ')} ($allowed allowed). Use begin_write().',
        );
      }
    }
  }

  if (violations.isEmpty) {
    stdout.writeln('Write transaction guard passed.');
    return;
  }
  stderr.writeln('Write transaction guard failed:');
  for (final violation in violations) {
    stderr.writeln(' - $violation');
  }
  exitCode = 1;
}

bool _isTestFile(String path) =>
    path.endsWith('_tests.rs') ||
    path.endsWith('/tests.rs') ||
    path.contains('_tests/') ||
    path.contains('/tests/');
