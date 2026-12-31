import 'dart:io';

final _guardScript = File('tool/quality/write_transaction_guard.dart')
    .absolute
    .path;

const _byHand = 'let tx = pool.begin_with("BEGIN IMMEDIATE").await?;\n';

Future<void> main() async {
  var failures = 0;

  Future<void> expectExit(
    String name,
    Map<String, String> files,
    int exit,
  ) async {
    final result = await _runFixture(files);
    if (result.exitCode == exit) {
      stdout.writeln('PASS $name');
      return;
    }
    failures += 1;
    stderr.writeln('FAIL $name: exit ${result.exitCode}\n${result.stderr}');
  }

  await expectExit('rejects a new handwritten transaction', <String, String>{
    'rust/alera-core/src/runtime/new_store.rs': _byHand,
  }, 1);
  await expectExit('rejects more than an exception allows', <String, String>{
    'rust/alera-core/src/runtime/store.rs': '$_byHand$_byHand',
  }, 1);
  await expectExit('allows listed lines, comments and tests', <String, String>{
    'rust/alera-core/src/runtime/store.rs': _byHand,
    'rust/alera-core/src/runtime/new_store.rs': '/// A BEGIN IMMEDIATE.\n',
    'rust/alera-core/src/runtime/new_store_tests.rs': _byHand,
  }, 0);

  if (failures > 0) exitCode = 1;
}

Future<ProcessResult> _runFixture(Map<String, String> files) async {
  final root = await Directory.systemTemp.createTemp('write_guard_');
  try {
    for (final folder in <String>[
      'rust/alera-core/src',
      'rust/alera-cli/src',
    ]) {
      await Directory('${root.path}/$folder').create(recursive: true);
    }
    for (final entry in files.entries) {
      final file = File('${root.path}/${entry.key}');
      await file.parent.create(recursive: true);
      await file.writeAsString(entry.value);
    }
    return await Process.run(Platform.resolvedExecutable, <String>[
      _guardScript,
    ], workingDirectory: root.path);
  } finally {
    await root.delete(recursive: true);
  }
}
