import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:path/path.dart' as p;

import 'changed_test_selection.dart';

/// Files for one `flutter test`, so the command line stays short on Windows.
const _filesPerRun = 60;
const _listedFiles = 40;
const _listedReasons = 8;

/// Runs the tests that belong to the changes since [base], with the changes
/// that are not committed yet. With [listOnly] it only says which.
Future<int> runChangedTests({
  required String repoRoot,
  required String base,
  required bool listOnly,
  required String flutter,
  required String dart,
  required String cargo,
  required int jobs,
  required Map<String, String> environment,
}) async {
  final List<String> changed;
  final List<String> files;
  final versionOnly = <String>{};
  try {
    final start = (await _git(repoRoot, <String>[
      'merge-base',
      base,
      'HEAD',
    ])).trim();
    final untracked = _paths(
      await _git(repoRoot, const <String>[
        'ls-files',
        '--others',
        '--exclude-standard',
        '-z',
      ]),
    );
    changed = <String>[
      // Both names of a renamed file count.
      ..._paths(
        await _git(repoRoot, <String>[
          'diff',
          '--name-only',
          '--no-renames',
          '-z',
          start,
        ]),
      ),
      ...untracked,
    ];
    files = <String>[
      for (final file in <String>[
        ..._paths(await _git(repoRoot, const <String>['ls-files', '-z'])),
        ...untracked,
      ])
        if (File(p.join(repoRoot, file)).existsSync()) file,
    ];
    for (final file in changed) {
      if (const <String>{
            'Cargo.toml',
            'Cargo.lock',
            'pubspec.yaml',
          }.contains(p.posix.basename(file)) &&
          changesOnlyOwnVersion(
            await _git(repoRoot, <String>['diff', '-U0', start, '--', file]),
          )) {
        versionOnly.add(file);
      }
    }
  } on ProcessException catch (error) {
    stderr.writeln('The changes since "$base" are unknown: ${error.message}');
    return 1;
  }

  final sources = <String, String>{};
  final plan = selectTests(
    changed: changed,
    versionOnly: versionOnly,
    files: files,
    read: (path) => sources[path] ??= utf8.decode(
      File(p.join(repoRoot, path)).readAsBytesSync(),
      allowMalformed: true,
    ),
  );
  stdout.writeln('${changed.length} changed files since $base.');
  _describe(plan).forEach(stdout.writeln);
  if (listOnly || plan.runs.isEmpty) return 0;

  final runner = _Runner(
    repoRoot: repoRoot,
    flutter: flutter,
    dart: dart,
    cargo: cargo,
    jobs: jobs,
    environment: <String, String>{
      ...withShortPath(environment, isWindows: Platform.isWindows),
      'CARGO_BUILD_JOBS': '$jobs',
      // Without it a Host under test changes the Agent settings of the user.
      'ALERA_TEST_ISOLATED_HOST': '1',
    },
  );
  final failed = <String>[
    for (final run in plan.runs)
      if (!await runner.run(run)) run.name,
  ];
  if (failed.isEmpty) {
    stdout.writeln('\nAll selected tests passed.');
    return 0;
  }
  stderr.writeln('\nFailed: ${failed.join(', ')}');
  return 1;
}

Iterable<String> _describe(TestPlan plan) sync* {
  for (final run in plan.runs) {
    final amount = switch (run) {
      TestRun(cargo: final cargo?) => 'cargo ${cargo.join(' ')}',
      TestRun(files: final files) when files.isEmpty => 'all tests',
      TestRun(:final files) => '${files.length} test files',
    };
    yield '\n${run.name}: $amount';
    yield '  because of ${_shortened(run.reasons, _listedReasons).join(', ')}';
    for (final file in _shortened(run.files.keys.toList(), _listedFiles)) {
      final reasons = run.files[file];
      yield reasons == null
          ? '  $file'
          : '  $file  <- ${_shortened(reasons, 2).join(', ')}';
    }
  }
  if (plan.runs.isEmpty) yield '\nNo tests belong to these changes.';
  if (plan.withoutTests.isNotEmpty) {
    yield '\nNo test uses: '
        '${_shortened(plan.withoutTests, _listedFiles).join(', ')}';
  }
  for (final note in plan.notes) {
    yield '\n$note';
  }
}

List<String> _shortened(List<String> values, int limit) =>
    values.length <= limit
    ? values
    : <String>[...values.take(limit), 'and ${values.length - limit} more'];

/// Whether [diff] of a manifest or a lock file raises only the version of a
/// package of this repository. Another package changes its checksum too.
bool changesOnlyOwnVersion(String diff) {
  final lines = const LineSplitter()
      .convert(diff)
      .skipWhile((line) => !line.startsWith('@@'))
      .where((line) => !line.startsWith('@@'))
      .toList();
  return lines.isNotEmpty &&
      lines.every(RegExp(r'^[+-]version\s*[:=]').hasMatch);
}

/// Drops repeated folders. Shells started from shells repeat them, and `cmd`
/// ignores a PATH of more than 8191 characters, which fails ten Host tests.
Map<String, String> withShortPath(
  Map<String, String> environment, {
  required bool isWindows,
}) {
  if (!isWindows) return environment;
  return <String, String>{
    for (final MapEntry(:key, :value) in environment.entries)
      key: key.toUpperCase() == 'PATH' ? _withoutRepeats(value) : value,
  };
}

String _withoutRepeats(String path) {
  final seen = <String>{};
  return path
      .split(';')
      .where((folder) {
        final name = folder.toLowerCase().replaceFirst(RegExp(r'[\\/]+$'), '');
        return name.isNotEmpty && seen.add(name);
      })
      .join(';');
}

List<String> _paths(String output) =>
    output.split('\u0000').where((path) => path.isNotEmpty).toList();

Future<String> _git(String repoRoot, List<String> arguments) async {
  final result = await Process.run(
    'git',
    arguments,
    workingDirectory: repoRoot,
    stdoutEncoding: utf8,
    stderrEncoding: utf8,
  );
  if (result.exitCode != 0) {
    throw ProcessException(
      'git',
      arguments,
      (result.stderr as String).trim(),
      result.exitCode,
    );
  }
  return result.stdout as String;
}

final _startedTests = RegExp(r'^running (\d+) tests?$');

final class const _Runner({
  required final String repoRoot,
  required final String flutter,
  required final String dart,
  required final String cargo,
  required final int jobs,
  required final Map<String, String> environment,
}) {
  Future<bool> run(TestRun run) async {
    stdout.writeln('\n== ${run.name}');
    final directory = p.join(repoRoot, run.directory);
    if (run.cargo case final arguments?) {
      final (:passed, :started) = await _start(cargo, arguments, directory);
      final all = run.cargoWithoutFilters;
      if (passed && started == 0 && all != null) {
        stdout.writeln('No test has these names. Running all of them.');
        return (await _start(cargo, all, directory)).passed;
      }
      return passed;
    }

    final needsFlutter = File(p.join(directory, 'pubspec.yaml'))
        .readAsStringSync()
        .contains('flutter_test:');
    final program = needsFlutter ? flutter : dart;
    if (!needsFlutter &&
        !(await _start(dart, const <String>['pub', 'get'], directory)).passed) {
      return false;
    }
    final files = run.files.keys.toList();
    var passed = true;
    for (
      var start = 0;
      start == 0 || start < files.length;
      start += _filesPerRun
    ) {
      final part = files.skip(start).take(_filesPerRun);
      final result = await _start(program, <String>[
        'test',
        '-j',
        '$jobs',
        ...part,
      ], directory);
      passed &= result.passed;
    }
    return passed;
  }

  Future<({bool passed, int started})> _start(
    String program,
    List<String> arguments,
    String directory,
  ) async {
    stdout.writeln('$program ${arguments.join(' ')}');
    final process = await Process.start(
      program,
      arguments,
      workingDirectory: directory,
      environment: environment,
      runInShell: Platform.isWindows,
    );
    var started = 0;
    await Future.wait(<Future<void>>[
      process.stdout
          .transform(const Utf8Decoder(allowMalformed: true))
          .transform(const LineSplitter())
          .forEach((line) {
            started += int.parse(_startedTests.firstMatch(line)?[1] ?? '0');
            stdout.writeln(line);
          }),
      process.stderr
          .transform(const Utf8Decoder(allowMalformed: true))
          .transform(const LineSplitter())
          .forEach(stderr.writeln),
    ]);
    return (passed: await process.exitCode == 0, started: started);
  }
}
